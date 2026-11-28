use engine_assets::{
    AssetRoot, DDS_INPUT_LIMIT, DdsFormat, DdsTexture, TextureColorSpace, cook_dds,
};
use std::{
    error::Error,
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
const LIMIT: usize = 512 * 1024 * 1024;

pub(crate) fn publish(path: &Path, bytes: &[u8], force: bool) -> Result<(), Box<dyn Error>> {
    publish_stream(path, force, |file| {
        file.write_all(bytes).map_err(Into::into)
    })
}
pub(crate) fn publish_stream(
    path: &Path,
    force: bool,
    produce: impl FnOnce(&mut fs::File) -> Result<(), Box<dyn Error>>,
) -> Result<(), Box<dyn Error>> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)
        .map_err(|e| format!("output directory {}: {e}", parent.display()))?;
    let name = path
        .file_name()
        .ok_or("output must name a file")?
        .to_string_lossy();
    let temp = parent.join(format!(
        ".{name}.{}-{}.tmp",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    ));
    let result = (|| -> Result<(), Box<dyn Error>> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
            .map_err(|e| format!("create temporary output {}: {e}", temp.display()))?;
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| produce(&mut file)))
            .map_err(|_| "output producer panicked before publication")??;
        file.sync_all()
            .map_err(|e| format!("flush temporary output {}: {e}", temp.display()))?;
        drop(file);
        if force {
            for attempt in 0..16 {
                match fs::rename(&temp, path) {
                    Ok(()) => break,
                    Err(error)
                        if cfg!(windows)
                            && matches!(error.raw_os_error(), Some(5 | 32 | 33))
                            && attempt < 15
                            && !path.is_dir() =>
                    {
                        // A bounded retry of the same operation; never change access/attributes.
                        std::thread::sleep(std::time::Duration::from_millis(
                            (5u64 << attempt).min(400),
                        ));
                    }
                    Err(error) => {
                        return Err(format!("replace output {}: {error}", path.display()).into());
                    }
                }
            }
        } else {
            // Same-directory hard link publishes a complete file without a clobber race.
            fs::hard_link(&temp,path).map_err(|e|format!("could not publish without overwrite (use a hard-link-capable output directory): {e}"))?;
            fs::remove_file(&temp)?;
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}
pub fn run(args: impl Iterator<Item = String>, check: bool) -> Result<(), Box<dyn Error>> {
    let mut args = args;
    let mut root = None;
    let mut output = None;
    let mut input = None;
    let mut format = None;
    let mut space = None;
    let mut force = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--root" => {
                if root.is_some() {
                    return Err("duplicate --root".into());
                }
                root = Some(PathBuf::from(
                    args.next().ok_or("--root needs a directory")?,
                ));
            }
            "--output" if !check => {
                if output.is_some() {
                    return Err("duplicate --output".into());
                }
                output = Some(PathBuf::from(args.next().ok_or("--output needs a file")?));
            }
            "--format" if !check => {
                if format.is_some() {
                    return Err("duplicate --format".into());
                }
                format = Some(match args.next().as_deref() {
                    Some("bc7") => DdsFormat::Bc7,
                    Some("bc5") => DdsFormat::Bc5,
                    Some("bc4") => DdsFormat::Bc4,
                    Some("rgba8") => DdsFormat::Rgba8,
                    _ => return Err("--format requires bc7, bc5, bc4 or rgba8".into()),
                });
            }
            "--space" if !check => {
                if space.is_some() {
                    return Err("duplicate --space".into());
                }
                space = Some(match args.next().as_deref() {
                    Some("srgb") => TextureColorSpace::Srgb,
                    Some("linear") => TextureColorSpace::Linear,
                    _ => return Err("--space requires srgb or linear".into()),
                });
            }
            "--force" if !check && !force => force = true,
            _ if arg.starts_with('-') => {
                return Err(format!("unknown/duplicate option {arg}").into());
            }
            _ => {
                if input.replace(arg).is_some() {
                    return Err("exactly one input texture is required".into());
                }
            }
        }
    }
    let root = AssetRoot::discover(root.as_deref())?;
    let input = input.ok_or("input texture is required")?;
    if check {
        let bytes = root.read_limited(&input, DDS_INPUT_LIMIT as u64)?;
        let dds = DdsTexture::parse(&bytes, LIMIT)?;
        let rgba = dds.to_rgba8(LIMIT)?;
        println!(
            "{}",
            serde_json::json!({"operation":"check-texture","format":dds.format,"color_space":dds.color_space,"width":dds.width,"height":dds.height,"stored_levels":dds.levels.len(),"fallback_levels":1+rgba.mips.len(),"dds_bytes":bytes.len(),"fallback_pixel_storage_bytes":rgba.pixel_storage_bytes(),"passed":true})
        );
        return Ok(());
    }
    let format = format.ok_or("cook-texture requires --format")?;
    let space = space.unwrap_or(if matches!(format, DdsFormat::Bc4 | DdsFormat::Bc5) {
        TextureColorSpace::Linear
    } else {
        TextureColorSpace::Srgb
    });
    let output = output.ok_or("cook-texture requires --output")?;
    if !output
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("dds"))
    {
        return Err("output must use .dds".into());
    }
    if output.exists() && !force {
        return Err("output exists; use --force to replace it".into());
    }
    let worker = std::thread::Builder::new()
        .name("ube-texture-cook".into())
        .spawn(move || cook_dds(&root, &input, format, space, LIMIT))?;
    let bytes = worker.join().map_err(|_| "texture cook worker failed")??;
    let dds = DdsTexture::parse(&bytes, LIMIT)?;
    let report = serde_json::json!({"operation":"cook-texture","format":format,"color_space":space,"width":dds.width,"height":dds.height,"mip_levels":dds.levels.len(),"dds_bytes":bytes.len(),"output":output,"worker_decode_and_encode":true});
    publish(&output, &bytes, force)?;
    println!("{report}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn complete_publication_preserves_existing_output_and_failed_targets() {
        let root = std::env::temp_dir().join(format!(
            "ube-dds-publish-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let root = fs::canonicalize(root).unwrap();
        let target = root.join("image.dds");
        publish(&target, b"original", false).unwrap();
        assert!(publish(&target, b"replacement", false).is_err());
        assert_eq!(fs::read(&target).unwrap(), b"original");
        publish(&target, b"replacement", true).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"replacement");
        assert!(publish(&root, b"bad", true).is_err());
        assert_eq!(fs::read(&target).unwrap(), b"replacement");
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            for hold_ms in [50, 900] {
                let locked = fs::OpenOptions::new()
                    .read(true)
                    .share_mode(0)
                    .open(&target)
                    .unwrap();
                let release = std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(hold_ms));
                    drop(locked);
                });
                let outcome = publish(&target, b"after sharing lock", true);
                release.join().unwrap();
                outcome.unwrap();
                assert_eq!(fs::read(&target).unwrap(), b"after sharing lock");
                assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
            }
            // Persistent sharing denial must remain an error, preserving the old file.
            let locked = fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(&target)
                .unwrap();
            assert!(publish(&target, b"must not replace while locked", true).is_err());
            drop(locked);
            assert_eq!(fs::read(&target).unwrap(), b"after sharing lock");
            assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
        }
        let temp = fs::canonicalize(std::env::temp_dir()).unwrap();
        assert_eq!(root.parent(), Some(temp.as_path()));
        assert!(
            root.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("ube-dds-publish-")
        );
        fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod stream_tests {
    use super::*;
    #[test]
    fn failed_or_panicking_streamed_producer_preserves_old_output_and_cleans_temp() {
        let parent = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../artifacts")
            .canonicalize()
            .unwrap();
        let dir = parent.join(format!(
            "pack-publication-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("assets.pak");
        fs::write(&path, b"original complete bundle").unwrap();
        for panic in [false, true] {
            let error = publish_stream(&path, true, |file| {
                file.write_all(b"incomplete prefix")?;
                if panic {
                    panic!("controlled producer panic");
                }
                Err("controlled producer failure".into())
            })
            .unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains(if panic { "panicked" } else { "failure" })
            );
            assert_eq!(fs::read(&path).unwrap(), b"original complete bundle");
            assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        }
        let resolved = dir.canonicalize().unwrap();
        assert_eq!(resolved.parent(), Some(parent.as_path()));
        assert!(
            resolved
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("pack-publication-test-")
        );
        fs::remove_dir_all(resolved).unwrap();
    }
}
