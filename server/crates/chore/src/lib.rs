mod api;
mod model;
mod store;

use rocket::{figment::Figment, Build, Rocket};

pub fn build(
    base: &'static str,
    build: Rocket<Build>,
    _config: &Figment,
) -> Result<Rocket<Build>, anyhow::Error> {
    store::init()?;
    log::info!("chore data at {:?}", store::path());
    Ok(api::build(base, build))
}
