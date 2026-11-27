use std::io::Write;

use serde::{Deserialize, Serialize};

pub const CLIENT_ID: &str = "30593";
pub const AUTHORIZATION_URL: &str =
    "https://anilist.co/login?apiVersion=v2&client_id=30593&response_type=token";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Config {
    pub anilist_api_key: String,
}

impl Config {
    pub fn check_auth() -> crate::Result<()> {
        let mut cfg = Config::load()?;
        if cfg.anilist_api_key.is_empty() {
            println!(
                "You are not logged in, mf needs access to keep your watching history up-to-date"
            );
            println!("Please go to {AUTHORIZATION_URL}");
            println!();
            println!(
                "After copying the key, press enter when ready (don't paste the contents here)"
            );
            print!("(don't paste the contents here)");
            std::io::stdout().flush()?;

            std::io::stdin().read_line(&mut String::new())?;

            let template = "Replace this text with your key";
            let edited = edit::edit(template)?;
            cfg.anilist_api_key = edited.trim().to_string();
            cfg.save()?;
        }
        Ok(())
    }

    pub fn load() -> crate::Result<Config> {
        let cfg: Config = confy::load("mf", Some("config"))?;
        Ok(cfg)
    }

    pub fn save(&self) -> crate::Result<()> {
        Ok(confy::store("mf", Some("config"), self)?)
    }

    pub fn path() -> crate::Result<std::path::PathBuf> {
        Ok(confy::get_configuration_file_path("mf", Some("config"))?)
    }
}
