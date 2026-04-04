use crate::settings_tab::{SettingsField, SettingsTabState};
use ratatui::{
    prelude::Stylize,
    style::{Color, Style},
    text::{Line, Span, Text},
    widgets::{Block, Borders, Paragraph, Wrap},
};

pub(crate) fn draw_settings_tab_body(
    frame: &mut ratatui::Frame<'_>,
    area: ratatui::layout::Rect,
    settings_tab: &SettingsTabState,
) {
    let lines = settings_tab
        .field_views()
        .into_iter()
        .flat_map(|field| {
            let prefix = if field.selected { "> " } else { "  " };
            let label = if field.field == SettingsField::ApplyButton {
                button_line(prefix, "Apply Replay Settings", field.selected, Color::Green)
            } else if field.selected {
                Line::from(format!("{prefix}{}: {}", field.field.title(), field.value))
                    .style(Style::default().fg(Color::Yellow).bold())
            } else {
                Line::from(format!("{prefix}{}: {}", field.field.title(), field.value))
            };

            let hint = Line::from(match field.field {
                SettingsField::ExecutionMode => {
                    "    Visual strategy only ignores live guard blockers. Full execution constraints re-applies them."
                }
                SettingsField::InitialBalance => {
                    "    Starting paper account equity used for replay balance tracking."
                }
                SettingsField::OrderSize => {
                    "    Contracts per signal. Each buy or sell signal opens this size."
                }
                SettingsField::StopLossPoints => {
                    "    Default stop distance in points. Used only when the active strategy leaves stop loss unset."
                }
                SettingsField::TakeProfitPoints => {
                    "    Default target distance in points. Used only when the active strategy leaves take profit unset."
                }
                SettingsField::SlippagePoints => {
                    "    Adverse fill offset applied on every entry and exit fill."
                }
                SettingsField::CommissionPerContract => {
                    "    Flat cost charged for each contract on every fill."
                }
                SettingsField::MaxContracts => {
                    "    Upper bound enforced when replay uses full execution constraints."
                }
                SettingsField::DailyLossLimit => {
                    "    Daily PnL buffer used by the paper guard when full constraints are enabled."
                }
                SettingsField::FlattenDeadlineUtc => {
                    "    New entries are blocked at or after this UTC time in full execution mode."
                }
                SettingsField::RequireDeliveryChannel => {
                    "    When on, full execution mode still requires a routing channel before paper entry."
                }
                SettingsField::ApplyButton => {
                    "    Rebuilds replay from bar 1 using the current replay settings and guard defaults."
                }
            });

            vec![label, hint]
        })
        .collect::<Vec<_>>();

    frame.render_widget(
        Paragraph::new(Text::from(lines))
            .block(Block::default().borders(Borders::ALL).title("Replay And Guard Settings"))
            .wrap(Wrap { trim: false }),
        area,
    );
}

fn button_line(prefix: &str, label: &str, selected: bool, tone: Color) -> Line<'static> {
    Line::from(vec![
        Span::raw(prefix.to_string()),
        Span::styled(
            format!("[ {label} ]"),
            if selected {
                Style::default().fg(Color::Black).bg(Color::Yellow).bold()
            } else {
                Style::default().fg(Color::White).bg(tone).bold()
            },
        ),
    ])
}
