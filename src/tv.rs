use std::net::{IpAddr, UdpSocket};
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;
use tokio::time::sleep;

use crate::{Error, Result};

const TV_MODEL: &str = "model:Google_TV_Streamer";
const PLAYER_PACKAGE: &str = "app.mpvnova.player";
const PLAYER_ACTIVITY: &str = "app.mpvnova.player/.ExternalPlayerActivity";
const POLL_INTERVAL: Duration = Duration::from_secs(5);

/// A Google TV Streamer reached over adb.
pub struct Tv {
    serial: String,
    /// The address of this computer on the TV's network.
    pub local_ip: IpAddr,
}

impl Tv {
    pub async fn find() -> Result<Self> {
        let devices = adb(&["devices", "-l"]).await?;
        let serial = pick_serial(&devices).ok_or_else(|| {
            Error::TvError("Google TV Streamer not found, run `adb connect <ip>:<port>`".into())
        })?;
        let routes = adb(&["-s", &serial, "shell", "ip route"]).await?;
        let tv_ip = route_source(&routes)
            .ok_or_else(|| Error::TvError("couldn't read the TV's IP address".into()))?;

        // Connecting a UDP socket sends nothing, it only selects the local route to the TV.
        let socket = UdpSocket::bind(("0.0.0.0", 0))?;
        socket.connect((tv_ip, 9))?;
        Ok(Self {
            serial,
            local_ip: socket.local_addr()?.ip(),
        })
    }

    pub async fn play(&self, url: &str) -> Result<()> {
        // A player left in the background would stay in the stack under the new one.
        self.close().await?;
        let output = self
            .shell(&format!(
                "am start -W -a android.intent.action.VIEW -n {PLAYER_ACTIVITY} -t 'video/*' -d '{url}'"
            ))
            .await?;
        // `am start` exits with 0 even when it fails.
        match output.lines().find(|line| line.starts_with("Error:")) {
            Some(line) => Err(Error::TvError(format!("is mpvNova installed? {line}"))),
            None => Ok(()),
        }
    }

    pub async fn close(&self) -> Result<()> {
        self.shell(&format!("am force-stop {PLAYER_PACKAGE}"))
            .await?;
        Ok(())
    }

    /// Returns once the player is closed. Failed checks count as still open, so
    /// a short network drop doesn't end playback.
    pub async fn wait_until_closed(&self) {
        loop {
            sleep(POLL_INTERVAL).await;
            let activities = self.shell("dumpsys activity activities").await;
            if matches!(activities, Ok(a) if !player_in_stack(&a)) {
                return;
            }
        }
    }

    async fn shell(&self, command: &str) -> Result<String> {
        adb(&["-s", &self.serial, "shell", command]).await
    }
}

async fn adb(args: &[&str]) -> Result<String> {
    let output = Command::new("adb")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .await
        .map_err(|e| Error::TvError(format!("Failed to run adb: {e}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(Error::TvError(stderr.trim().to_string()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn pick_serial(devices: &str) -> Option<String> {
    devices.lines().find_map(|line| {
        let mut words = line.split_whitespace();
        let serial = words.next()?;
        let online = words.next()? == "device";
        (online && words.any(|w| w == TV_MODEL)).then(|| serial.to_string())
    })
}

fn route_source(routes: &str) -> Option<IpAddr> {
    let mut words = routes.split_whitespace();
    words.find(|w| *w == "src")?;
    words.next()?.parse().ok()
}

/// Checks the activity stack and not the top activity, because the screensaver
/// goes on top of a paused player without closing it.
fn player_in_stack(activities: &str) -> bool {
    let record = format!("u0 {PLAYER_PACKAGE}/");
    activities
        .lines()
        .any(|line| line.contains("Hist") && line.contains(&record))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEVICES: &str = "List of devices attached
adb-RFCYA15R40Z-EFmS8F._adb-tls-connect._tcp device product:pa1qxeea model:SM_S931B device:pa1q transport_id:727
192.168.1.136:1111     offline product:kirkwood model:Google_TV_Streamer device:kirkwood transport_id:1
192.168.1.136:45623    device product:kirkwood model:Google_TV_Streamer device:kirkwood transport_id:872
emulator-5554          device product:sdk_gphone64_arm64 model:sdk_gphone64_arm64 device:emu64a transport_id:800
";

    #[test]
    fn picks_online_tv() {
        assert_eq!(pick_serial(DEVICES).unwrap(), "192.168.1.136:45623");
    }

    #[test]
    fn no_tv_connected() {
        assert_eq!(pick_serial("List of devices attached\n\n"), None);
    }

    #[test]
    fn reads_route_source() {
        let routes = "192.168.1.0/24 dev wlan0 proto kernel scope link src 192.168.1.136 \n";
        assert_eq!(
            route_source(routes).unwrap().to_string(),
            "192.168.1.136"
        );
    }

    #[test]
    fn finds_player_under_screensaver() {
        let activities = "topResumedActivity=ActivityRecord{d1cd981 u0 com.google.android.apps.tv.dreamx/android.service.dreams.DreamActivity t37618}
    * Hist  #0: ActivityRecord{5131fda u0 app.mpvnova.player/.ExternalPlayerActivity t37619}
";
        assert!(player_in_stack(activities));
    }

    #[test]
    fn ignores_closed_player() {
        let activities = "mLastPausedActivity: ActivityRecord{5131fda u0 app.mpvnova.player/.ExternalPlayerActivity t37619}
    * Hist  #0: ActivityRecord{71591cd u0 com.google.android.apps.tv.launcherx/.home.HomeActivity t37580}
";
        assert!(!player_in_stack(activities));
    }
}
