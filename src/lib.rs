use config as config_crate;
use directories::ProjectDirs;
use once_cell::sync::Lazy;
use serde::{Deserialize, Serialize};
use std::fs;

pub static CONFIG: Lazy<Config> = Lazy::new(|| Config::load());

static PROJ: Lazy<ProjectDirs> = Lazy::new(|| {
    ProjectDirs::from("com", "jdjfisher", "back-track")
        .expect("Could not determine platform directories")
});

fn config_path() -> std::path::PathBuf {
    let config_dir = PROJ.config_dir();
    fs::create_dir_all(config_dir).unwrap();

    config_dir.join("config.toml")
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Config {
    pub socket_path: String,
    pub buffer_duration_secs: usize,
    pub input_device_name: String,
    pub input_reconnect_secs: u64,
}

static DEFAULT_CONFIG: &str = r#"
socket_path = "/tmp/back-track.sock"
buffer_duration_secs = 10
input_device_name = "HELIX Audio"
input_reconnect_secs = 5
"#;

impl Config {
    pub fn load() -> Self {
        let path = config_path();

        // Create default if missing
        if !path.exists() {
            println!(
                "Config file not found at {:?}, creating default config.",
                path
            );
            fs::write(&path, DEFAULT_CONFIG).expect("Failed to write default config");
        }

        // Load and deserialize
        config_crate::Config::builder()
            .add_source(config_crate::File::from(path))
            .build()
            .unwrap()
            .try_deserialize()
            .unwrap()
    }
}
