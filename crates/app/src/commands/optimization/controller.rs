use super::*;

#[derive(Clone, Debug)]
enum EvolutionPhase {
    Screening {
        population: Vec<ReplayStrategyConfig>,
        training_summaries: Vec<TrainingObjectiveSummary>,
        next_index: usize,
    },
    Validation {
        population: Vec<ReplayStrategyConfig>,
        training_summaries: Vec<TrainingObjectiveSummary>,
        survivors: Vec<GenerationSurvivor>,
        evaluated: Vec<EvaluatedCandidate>,
        next_index: usize,
    },
}

#[derive(Debug)]
pub(crate) struct EvolutionRuntime {
    pub(crate) session_key: String,
    pub(crate) search_space: OptimizationSearchSpace,
    pub(crate) simulation_settings: SimulationSettings,
    pub(crate) optimization_window: WalkForwardWindow,
    pub(crate) validation_window: WalkForwardWindow,
    pub(crate) test_window: WalkForwardWindow,
    pub(crate) validation_slices: Vec<WalkForwardWindow>,
    pub(crate) generation: usize,
    pub(crate) total_evaluations: usize,
    pub(crate) survivor_budget: usize,
    pub(crate) rng_seed: u64,
    pub(crate) session_started_at: Instant,
    pub(crate) generation_started_at: Instant,
    pub(crate) incumbent: Option<OptimizationCandidate>,
    pub(crate) elite_archive: Vec<OptimizationCandidate>,
    pub(crate) convergence: Vec<OptimizationGenerationPoint>,
    phase: EvolutionPhase,
}

pub(crate) struct EvolutionOptimizerController<'a> {
    repository: &'a SqliteRepository,
    request: HistoricalDataRequest,
    bars: Vec<Bar>,
    backtest_config: BacktestConfig,
    snapshot: Option<OptimizationSessionSnapshot>,
    initial_strategy_config: Option<ReplayStrategyConfig>,
    initial_simulation_settings: Option<SimulationSettings>,
    runtime: Option<EvolutionRuntime>,
}

impl<'a> EvolutionOptimizerController<'a> {
    pub(crate) fn new(
        repository: &'a SqliteRepository,
        bars: Vec<Bar>,
        request: HistoricalDataRequest,
        backtest_config: BacktestConfig,
    ) -> Result<Self> {
        let snapshot = repository
            .load_optimizer_state_json()?
            .map(|payload| serde_json::from_str::<OptimizationSessionSnapshot>(&payload))
            .transpose()?
            .and_then(|mut snapshot| {
                if !eval::snapshot_matches_current_request(&request, &snapshot)
                    || !eval::snapshot_matches_current_split_policy(&bars, &request, &snapshot)
                {
                    return None;
                }
                eval::hydrate_snapshot_window_indices(&bars, &mut snapshot);
                if snapshot.status == OptimizationSessionStatus::Running {
                    snapshot.status = OptimizationSessionStatus::Paused;
                    snapshot.latest_status = "Recovered the previous optimizer checkpoint in a paused state. Press s to resume.".to_string();
                }
                if snapshot.session_key.is_empty() {
                    snapshot.session_key = eval::generate_optimizer_session_key(
                        snapshot.root.as_str(),
                        snapshot.search_space.strategy_config.strategy_name(),
                    );
                }
                Some(snapshot)
            });
        let initial_strategy_config = snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.incumbent.as_ref().map(|candidate| candidate.config));
        let initial_simulation_settings =
            snapshot.as_ref().map(|snapshot| snapshot.simulation_settings);

        Ok(Self {
            repository,
            request,
            bars,
            backtest_config,
            snapshot,
            initial_strategy_config,
            initial_simulation_settings,
            runtime: None,
        })
    }

    pub(crate) fn initial_strategy_config(&self) -> Option<ReplayStrategyConfig> {
        self.snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.incumbent.as_ref().map(|candidate| candidate.config))
            .or(self.initial_strategy_config)
    }

    pub(crate) fn initial_simulation_settings(&self) -> Option<SimulationSettings> {
        self.snapshot
            .as_ref()
            .map(|snapshot| snapshot.simulation_settings)
            .or(self.initial_simulation_settings)
    }

    fn persist_snapshot(&self) -> Result<()> {
        if let Some(snapshot) = &self.snapshot {
            self.repository.save_optimizer_state_json(&serde_json::to_string(snapshot)?)?;
        }
        Ok(())
    }

    fn reuse_archive_for(
        &self,
        search_space: OptimizationSearchSpace,
        simulation_settings: SimulationSettings,
    ) -> Option<&OptimizationSessionSnapshot> {
        self.snapshot.as_ref().filter(|snapshot| {
            snapshot.search_space.strategy_config.strategy_name()
                == search_space.strategy_config.strategy_name()
                && snapshot.simulation_settings == simulation_settings
                && snapshot.search_space == search_space
                && snapshot.root == self.request.root.as_str()
                && snapshot.timeframe == self.request.timeframe.label()
                && snapshot.request_start == self.request.start
                && snapshot.request_end == self.request.end
        })
    }

    fn runtime_matches_request(
        &self,
        search_space: OptimizationSearchSpace,
        simulation_settings: SimulationSettings,
    ) -> bool {
        self.runtime.as_ref().is_some_and(|runtime| {
            runtime.search_space == search_space
                && runtime.simulation_settings == simulation_settings
        })
    }

    fn seed_candidates_for_search(
        &self,
        search_space: OptimizationSearchSpace,
    ) -> Vec<ReplayStrategyConfig> {
        let Some(snapshot) = &self.snapshot else {
            return Vec::new();
        };
        if snapshot.search_space.strategy_config.strategy_name()
            != search_space.strategy_config.strategy_name()
        {
            return Vec::new();
        }

        let mut seeds = Vec::new();
        if let Some(incumbent) = &snapshot.incumbent {
            seeds.push(incumbent.config);
        }
        seeds.extend(snapshot.elite_candidates.iter().map(|candidate| candidate.config));
        seeds
    }

    fn build_runtime(
        &self,
        search_space: OptimizationSearchSpace,
        simulation_settings: SimulationSettings,
        continue_snapshot: Option<&OptimizationSessionSnapshot>,
    ) -> Result<EvolutionRuntime> {
        let (optimization_window, validation_window, test_window) = eval::walk_forward_windows(
            &self.bars,
            &self.request,
            search_space.walk_forward_training_percent,
        )?;
        let validation_slices = eval::split_walk_forward_window(
            &validation_window,
            search_space.validation_slice_count,
        );
        let generation_budget = search_space.candidate_budget.count();
        let survivor_budget = eval::optimization_stage_two_survivor_count(generation_budget);
        let seed_candidates = self.seed_candidates_for_search(search_space);
        let mut rng_seed = eval::optimization_seed(&search_space);
        eval::fold_usize(&mut rng_seed, generation_budget);
        let population = eval::build_generation_population(
            search_space,
            generation_budget,
            &mut rng_seed,
            &seed_candidates,
        );

        Ok(EvolutionRuntime {
            session_key: continue_snapshot
                .map(|snapshot| snapshot.session_key.clone())
                .filter(|session_key| !session_key.is_empty())
                .unwrap_or_else(|| {
                    eval::generate_optimizer_session_key(
                        self.request.root.as_str(),
                        search_space.strategy_config.strategy_name(),
                    )
                }),
            search_space,
            simulation_settings,
            optimization_window,
            validation_window,
            test_window,
            validation_slices,
            generation: continue_snapshot
                .map_or(1, |snapshot| snapshot.generation.saturating_add(1)),
            total_evaluations: continue_snapshot.map_or(0, |snapshot| snapshot.total_evaluations),
            survivor_budget,
            rng_seed,
            session_started_at: Instant::now(),
            generation_started_at: Instant::now(),
            incumbent: continue_snapshot.and_then(|snapshot| snapshot.incumbent.clone()),
            elite_archive: continue_snapshot
                .map(|snapshot| snapshot.elite_candidates.clone())
                .unwrap_or_default(),
            convergence: continue_snapshot
                .map(|snapshot| snapshot.convergence.clone())
                .unwrap_or_default(),
            phase: EvolutionPhase::Screening {
                population,
                training_summaries: Vec::with_capacity(generation_budget),
                next_index: 0,
            },
        })
    }

    fn refresh_snapshot(
        &mut self,
        status: OptimizationSessionStatus,
        current_phase: impl Into<String>,
        latest_status: impl Into<String>,
        generation_progress: usize,
    ) -> Result<OptimizationSessionSnapshot> {
        let runtime =
            self.runtime.as_ref().expect("runtime should exist while refreshing snapshot");
        let elapsed = runtime.session_started_at.elapsed().as_secs_f64();
        let evaluations_per_second =
            if elapsed <= f64::EPSILON { 0.0 } else { runtime.total_evaluations as f64 / elapsed };
        let snapshot = OptimizationSessionSnapshot {
            session_key: runtime.session_key.clone(),
            status,
            root: self.request.root.as_str().to_string(),
            timeframe: self.request.timeframe.label().to_string(),
            request_start: self.request.start,
            request_end: self.request.end,
            search_space: runtime.search_space,
            simulation_settings: runtime.simulation_settings,
            optimization_window: runtime.optimization_window.window.clone(),
            validation_window: runtime.validation_window.window.clone(),
            test_window: runtime.test_window.window.clone(),
            generation: runtime.generation,
            generation_budget: runtime.search_space.candidate_budget.count(),
            generation_progress,
            total_evaluations: runtime.total_evaluations,
            evaluations_per_second,
            survivor_budget: runtime.survivor_budget,
            current_phase: current_phase.into(),
            latest_status: latest_status.into(),
            incumbent: runtime.incumbent.clone(),
            elite_candidates: runtime.elite_archive.clone(),
            convergence: runtime.convergence.clone(),
        };
        self.snapshot = Some(snapshot.clone());
        self.persist_snapshot()?;
        Ok(snapshot)
    }
}

impl ReplayOptimizer for EvolutionOptimizerController<'_> {
    fn snapshot(&self) -> Option<OptimizationSessionSnapshot> {
        self.snapshot.clone()
    }

    fn start_or_resume(
        &mut self,
        search_space: OptimizationSearchSpace,
        simulation_settings: SimulationSettings,
    ) -> Result<OptimizationSessionSnapshot> {
        eval::validate_trade_management_search_space(&search_space)?;

        let restarting_with_new_settings = self.runtime.is_some()
            && !self.runtime_matches_request(search_space, simulation_settings);

        if self.runtime.is_none() || restarting_with_new_settings {
            let reusable = self.reuse_archive_for(search_space, simulation_settings).cloned();
            self.runtime =
                Some(self.build_runtime(search_space, simulation_settings, reusable.as_ref())?);
        }

        let latest_status = if restarting_with_new_settings {
            format!(
                "Started a fresh search with the current settings. Screening {} candidates on the training window.",
                search_space.candidate_budget.count()
            )
        } else {
            format!(
                "Generation {} started. Screening {} candidates on the training window.",
                self.runtime.as_ref().map(|runtime| runtime.generation).unwrap_or(0),
                search_space.candidate_budget.count()
            )
        };

        self.refresh_snapshot(
            OptimizationSessionStatus::Running,
            "generation_screen",
            latest_status,
            0,
        )
    }

    fn pause(&mut self) -> Result<OptimizationSessionSnapshot> {
        if self.runtime.is_none() && self.snapshot.is_some() {
            let mut snapshot = self.snapshot.clone().expect("checked above");
            snapshot.status = OptimizationSessionStatus::Paused;
            snapshot.latest_status =
                "Optimizer paused. Replay the incumbent or press s to resume.".to_string();
            self.snapshot = Some(snapshot.clone());
            self.persist_snapshot()?;
            return Ok(snapshot);
        }

        let (phase, generation_progress) = match self.runtime.as_ref().map(|runtime| &runtime.phase)
        {
            Some(EvolutionPhase::Screening { next_index, .. }) => {
                ("generation_screen", *next_index)
            }
            Some(EvolutionPhase::Validation { next_index, survivors, .. }) => (
                "generation_validation",
                self.runtime.as_ref().map_or(0, |runtime| {
                    runtime.search_space.candidate_budget.count()
                        + (*next_index).min(survivors.len())
                }),
            ),
            None => ("idle", 0),
        };

        self.refresh_snapshot(
            OptimizationSessionStatus::Paused,
            phase,
            "Optimizer paused. Replay the incumbent or press s to resume.".to_string(),
            generation_progress,
        )
    }

    fn step(&mut self) -> Result<Option<OptimizationSessionSnapshot>> {
        if self.runtime.is_none() {
            return Ok(None);
        }
        let Some(snapshot) = self.snapshot.as_ref() else {
            return Ok(None);
        };
        if snapshot.status != OptimizationSessionStatus::Running {
            return Ok(None);
        }

        let mut generation_completed = false;
        let (phase_label, latest_status, generation_progress, next_phase) = {
            let runtime = self.runtime.as_mut().expect("checked above");
            match &mut runtime.phase {
                EvolutionPhase::Screening { population, training_summaries, next_index } => {
                    if *next_index < population.len() {
                        let candidate_index = *next_index;
                        let config = population[candidate_index];
                        let summary = eval::evaluate_training_objective(
                            candidate_index,
                            config,
                            &runtime.optimization_window,
                            &self.backtest_config,
                            &runtime.search_space,
                            &runtime.simulation_settings,
                        )?;
                        training_summaries.push(summary);
                        *next_index += 1;
                        runtime.total_evaluations += 1;
                        (
                            "generation_screen".to_string(),
                            format!(
                                "Generation {} screening {}/{} training candidates.",
                                runtime.generation,
                                *next_index,
                                population.len()
                            ),
                            *next_index,
                            None,
                        )
                    } else {
                        let survivors = eval::top_training_survivors(
                            training_summaries,
                            runtime.survivor_budget,
                        )
                        .into_iter()
                        .map(|summary| GenerationSurvivor {
                            candidate_index: summary.candidate_index,
                            config: population[summary.candidate_index],
                        })
                        .collect::<Vec<_>>();
                        (
                            "generation_validation".to_string(),
                            format!(
                                "Generation {} validating the top {} survivors on validation/test windows.",
                                runtime.generation,
                                runtime.survivor_budget.min(population.len())
                            ),
                            runtime.search_space.candidate_budget.count(),
                            Some(EvolutionPhase::Validation {
                                population: population.clone(),
                                training_summaries: training_summaries.clone(),
                                survivors,
                                evaluated: Vec::new(),
                                next_index: 0,
                            }),
                        )
                    }
                }
                EvolutionPhase::Validation {
                    population: _population,
                    training_summaries,
                    survivors,
                    evaluated,
                    next_index,
                } => {
                    if *next_index < survivors.len() {
                        let survivor = survivors[*next_index].clone();
                        let mut candidate = eval::evaluate_candidate(
                            survivor.candidate_index,
                            survivor.config,
                            &runtime.optimization_window,
                            &runtime.validation_window,
                            &runtime.test_window,
                            &runtime.validation_slices,
                            &self.backtest_config,
                            &runtime.search_space,
                            &runtime.simulation_settings,
                        )?;
                        candidate.training_rank = eval::training_rank_for_candidate(
                            training_summaries,
                            candidate.candidate_index,
                        );
                        evaluated.push(candidate.clone());
                        runtime.total_evaluations += 1;
                        *next_index += 1;

                        let candidate_view = persistence::optimization_candidate_record(
                            candidate,
                            &runtime.search_space,
                        );
                        persistence::merge_candidate_into_archive(
                            &mut runtime.elite_archive,
                            candidate_view,
                            runtime.search_space.mode,
                        );
                        runtime.incumbent = runtime.elite_archive.first().cloned();

                        (
                            "generation_validation".to_string(),
                            format!(
                                "Generation {} fully evaluated {}/{} survivors.",
                                runtime.generation,
                                *next_index,
                                survivors.len()
                            ),
                            runtime.search_space.candidate_budget.count() + *next_index,
                            None,
                        )
                    } else {
                        evaluated.sort_by(eval::compare_validation_candidates);
                        let best_score = evaluated
                            .first()
                            .map(|candidate| candidate.validation_score)
                            .unwrap_or(0.0);
                        let incumbent_score = runtime
                            .elite_archive
                            .first()
                            .map(|candidate| candidate.validation_score)
                            .unwrap_or(best_score);
                        let median_score = if evaluated.is_empty() {
                            0.0
                        } else {
                            evaluated[evaluated.len() / 2].validation_score
                        };
                        let best_objective = evaluated
                            .first()
                            .map(|candidate| candidate.validation_objective_value)
                            .unwrap_or(0.0);
                        runtime.convergence.push(OptimizationGenerationPoint {
                            generation: runtime.generation,
                            best_validation_score: best_score,
                            median_validation_score: median_score,
                            best_validation_objective: best_objective,
                            incumbent_validation_score: incumbent_score,
                        });
                        generation_completed = true;

                        let seed_candidates = runtime
                            .elite_archive
                            .iter()
                            .map(|candidate| candidate.config)
                            .collect::<Vec<_>>();
                        runtime.generation = runtime.generation.saturating_add(1);
                        runtime.generation_started_at = Instant::now();
                        let population = eval::build_generation_population(
                            runtime.search_space,
                            runtime.search_space.candidate_budget.count(),
                            &mut runtime.rng_seed,
                            &seed_candidates,
                        );
                        (
                            "generation_screen".to_string(),
                            format!(
                                "Generation {} ready. The incumbent archive has {} candidates.",
                                runtime.generation,
                                runtime.elite_archive.len()
                            ),
                            0,
                            Some(EvolutionPhase::Screening {
                                population,
                                training_summaries: Vec::with_capacity(
                                    runtime.search_space.candidate_budget.count(),
                                ),
                                next_index: 0,
                            }),
                        )
                    }
                }
            }
        };

        if let Some(next_phase) = next_phase {
            self.runtime.as_mut().expect("checked above").phase = next_phase;
        }

        if generation_completed {
            let records = {
                let runtime = self.runtime.as_mut().expect("checked above");
                persistence::persist_completed_generation_artifacts(
                    self.repository,
                    runtime,
                    &self.backtest_config,
                )?;
                persistence::optimized_strategy_result_records(runtime)?
            };
            persistence::persist_strategy_leaderboard_entries(self.repository, &records)?;
        }

        let snapshot = self.refresh_snapshot(
            OptimizationSessionStatus::Running,
            phase_label,
            latest_status,
            generation_progress,
        )?;
        Ok(Some(snapshot))
    }
}
