//! `SOUNDPEATS_DEMO`: simulated earbuds instead of real ones, to look at the screens (and take
//! screenshots of them) without any. A comma-separated list of simulated models (e.g. `C30`;
//! `1` is the Air6 Pro) and a scene to show on top.

use peats::sim::{self, Simulator};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scene {
    Disconnected,
    /// Progress, an error, ringing, a fit test running.
    Busy,
    /// A dialog.
    Confirm,
    /// A newer release is available.
    Update,
}

pub fn from_env() -> Option<(Simulator, Option<Scene>)> {
    let value = std::env::var("SOUNDPEATS_DEMO").ok()?;
    let (mut models, mut scene) = (Vec::new(), None);
    for word in value.split(',').map(str::trim) {
        match word {
            "1" => {}
            "disconnected" => scene = Some(Scene::Disconnected),
            "busy" => scene = Some(Scene::Busy),
            "confirm" => scene = Some(Scene::Confirm),
            "update" => scene = Some(Scene::Update),
            name => models.extend(sim::find(name)),
        }
    }
    if models.is_empty() {
        models.extend(sim::find("Air6 Pro"));
    }
    Some((Simulator::new(&models), scene))
}
