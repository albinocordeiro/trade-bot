use anyhow::{Context, Result};
use std::io::ErrorKind;

pub fn load_dotenv() -> Result<()> {
    // Load a local .env file early so both application secrets and RUST_LOG can come from one place.
    match dotenvy::dotenv() {
        Ok(_) => Ok(()),
        Err(dotenvy::Error::Io(error)) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).context("failed to load .env"),
    }
}
