//! Explicit per-game storage roots. Creation never follows a reparse boundary.
use crate::{save_format::GameIdentity, save_fs::NativeSaveFs};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Debug, thiserror::Error)]
pub enum UserDataError {
    #[error("invalid user-data identity or configuration: {0}")]
    Invalid(String),
    #[error("APPDATA is unavailable; supply an explicit user-data base directory")]
    RoamingUnavailable,
    #[error("user-data filesystem: {0}")]
    Io(#[from] io::Error),
}
#[derive(Clone, Debug)]
pub struct UserDataPaths {
    root: PathBuf,
    saves: PathBuf,
    logs: PathBuf,
}
impl UserDataPaths {
    /// Uses the process's configured roaming location, without inventing a
    /// USERPROFILE/AppData path or falling back to the working directory.
    pub fn from_roaming(identity: &GameIdentity) -> Result<Self, UserDataError> {
        let base = std::env::var_os("APPDATA")
            .filter(|v| !v.is_empty())
            .ok_or(UserDataError::RoamingUnavailable)?;
        Self::from_base(Path::new(&base), identity)
    }
    /// Existing absolute base only. Tests/portable hosts pass an isolated base;
    /// the game still receives its own validated studio/game namespace.
    pub fn from_base(
        base: impl AsRef<Path>,
        identity: &GameIdentity,
    ) -> Result<Self, UserDataError> {
        let canonical = GameIdentity::new(identity.studio(), identity.game())
            .map_err(UserDataError::Invalid)?;
        if canonical != *identity {
            return Err(UserDataError::Invalid("identity must be canonical".into()));
        }
        let base = NativeSaveFs::new(base)?.root().to_path_buf();
        let studio = child(&base, identity.studio())?;
        let root = child(&studio, identity.game())?;
        let saves = child(&root, "saves")?;
        let logs = child(&root, "logs")?;
        Ok(Self { root, saves, logs })
    }
    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn saves(&self) -> &Path {
        &self.saves
    }
    pub fn logs(&self) -> &Path {
        &self.logs
    }
    pub fn settings(&self) -> PathBuf {
        self.root.join("settings.toml")
    }
}
fn child(parent: &Path, name: &str) -> Result<PathBuf, UserDataError> {
    NativeSaveFs::new(parent)?;
    let target = parent.join(name);
    match fs::create_dir(&target) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e.into()),
    }
    Ok(NativeSaveFs::new(target)?.root().to_path_buf())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> PathBuf {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../artifacts/phase-4")
            .canonicalize()
            .unwrap();
        let dir = base.join(format!(
            "user-data-{}",
            engine_assets::AssetId::random().unwrap()
        ));
        fs::create_dir(&dir).unwrap();
        dir
    }
    #[test]
    fn scoped_paths_reopen_and_keep_other_games_and_unrelated_content() {
        let base = fixture();
        let id = GameIdentity::new("Studio", "Survival").unwrap();
        let a = UserDataPaths::from_base(&base, &id).unwrap();
        assert_eq!(a.root(), base.join("studio/survival"));
        assert!(a.saves().is_dir() && a.logs().is_dir());
        assert_eq!(a.settings(), a.root().join("settings.toml"));
        fs::write(a.settings(), "unrelated settings preserved").unwrap();
        let b = UserDataPaths::from_base(&base, &GameIdentity::new("studio", "other").unwrap())
            .unwrap();
        assert_ne!(a.root(), b.root());
        assert_eq!(
            UserDataPaths::from_base(&base, &id).unwrap().root(),
            a.root()
        );
        assert_eq!(
            fs::read_to_string(a.settings()).unwrap(),
            "unrelated settings preserved"
        );
        assert!(UserDataPaths::from_base("relative", &id).is_err());
        let blocked = fixture();
        fs::write(blocked.join("studio"), "foreign").unwrap();
        assert!(UserDataPaths::from_base(&blocked, &id).is_err());
        assert_eq!(
            fs::read_to_string(blocked.join("studio")).unwrap(),
            "foreign"
        );
        let mut config = crate::AppConfig::new("isolated user-data test")
            .with_identity("studio", "survival")
            .unwrap()
            .with_user_data_base(&base);
        assert!(config.user_data_paths().is_none());
        assert_eq!(
            config.initialize_user_data().unwrap().unwrap().root(),
            a.root()
        );
        let mut anonymous = crate::AppConfig::new("no owner profile access");
        assert!(anonymous.initialize_user_data().unwrap().is_none());
        assert!(
            anonymous
                .with_user_data_base(&base)
                .initialize_user_data()
                .is_err()
        );
    }
    #[cfg(windows)]
    #[test]
    fn native_junction_root_and_child_are_rejected_without_following_or_removing_targets() {
        use std::{os::windows::process::CommandExt, process::Command};
        let base = fixture();
        let outside = fixture();
        fs::write(outside.join("sentinel"), b"keep").unwrap();
        let link = base.join("alias");
        let junction = |path: &Path| {
            let quote = |p: &Path| format!("'{}'", p.display().to_string().replace('\'', "''"));
            let script = format!(
                "New-Item -ItemType Junction -Path {} -Value {} -ErrorAction Stop | Out-Null",
                quote(path),
                quote(&outside)
            );
            let output = Command::new("powershell")
                .args([
                    "-NoLogo",
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    &script,
                ])
                .creation_flags(0x08000000)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
        };
        junction(&link);
        let id = GameIdentity::new("studio", "survival").unwrap();
        assert!(UserDataPaths::from_base(&link, &id).is_err());
        fs::create_dir_all(base.join("studio/survival")).unwrap();
        junction(&base.join("studio/survival/saves"));
        assert!(UserDataPaths::from_base(&base, &id).is_err());
        assert_eq!(fs::read(outside.join("sentinel")).unwrap(), b"keep");
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 1);
        println!("USER_DATA_JUNCTION_ACCEPTANCE {}", base.display());
    }
}
