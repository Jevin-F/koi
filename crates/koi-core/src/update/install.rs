//! Installing a release: its disk image is downloaded and checked, the app
//! is copied out of it beside the others of that version, and once Koi has
//! quit a small script swaps it in for the running app.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::{CHECKSUMS, Release};

/// Name of the app inside the disk image and of the unpacked copy.
const APP_NAME: &str = "Koi.app";

/// Waits for Koi to exit, puts the new app in place of the old one, putting
/// the old one back if that fails, and opens it if asked to. Arguments: Koi's
/// pid, the installed app, the new app, a place for the old app, and `1` to
/// open the app afterwards.
const SWAP_SCRIPT: &str = r#"
pid=$1 app=$2 new=$3 old=$4 relaunch=$5
while kill -0 "$pid" 2>/dev/null; do sleep 0.2; done
rm -rf "$old"
if mv "$app" "$old"; then
    if mv "$new" "$app"; then rm -rf "$old"; else mv "$old" "$app"; fi
fi
if [ "$relaunch" = 1 ]; then open "$app"; fi
"#;

/// The app bundle `executable` runs from, such as `/Applications/Koi.app`
/// for `/Applications/Koi.app/Contents/MacOS/koi`; `None` outside a bundle.
pub fn bundle_of(executable: &Path) -> Option<PathBuf> {
    let bundle = executable.parent()?.parent()?.parent()?;
    bundle
        .extension()
        .is_some_and(|extension| extension == "app")
        .then(|| bundle.to_owned())
}

/// Whether `bundle` can be replaced: its folder takes new files.
pub fn can_replace(bundle: &Path) -> bool {
    let Some(folder) = bundle.parent() else {
        return false;
    };
    let probe = folder.join(format!(".koi-update-{}", std::process::id()));
    let writable = fs::write(&probe, b"").is_ok();
    let _ = fs::remove_file(&probe);
    writable
}

/// The app unpacked earlier into `dir`, if any.
pub fn unpacked(dir: &Path) -> Option<PathBuf> {
    let app = dir.join(APP_NAME);
    app.is_dir().then_some(app)
}

/// Downloads the disk image of `release` into `dir`, checks it against the
/// release's published checksums and copies the app out of it. Returns the
/// unpacked app.
pub fn prepare(release: &Release, dir: &Path) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let name = release.disk_image();
    let sums = run(super::curl()
        .args(["-fsSL", "--max-time", "30"])
        .arg(release.download_url(CHECKSUMS)))?;
    let expected = checksum_of(&sums, &name)
        .ok_or_else(|| io::Error::other(format!("{CHECKSUMS} does not list {name}")))?;
    let file = dir.join(&name);
    run(super::curl()
        .args(["-fsSL", "--max-time", "900", "-o"])
        .arg(&file)
        .arg(release.download_url(&name)))?;
    if !sha256_of(&file)?.eq_ignore_ascii_case(&expected) {
        let _ = fs::remove_file(&file);
        return Err(io::Error::other(format!(
            "{name} does not match its published checksum"
        )));
    }
    let app = unpack(&file, dir)?;
    let _ = fs::remove_file(&file);
    Ok(app)
}

/// The checksum of file `name` in `sums`, lines of `sha256sum` output: the
/// checksum, then the name after a space and a space or `*`.
fn checksum_of(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (sum, file) = line.split_once(' ')?;
        let file = file.strip_prefix([' ', '*'])?;
        (file == name).then(|| sum.to_owned())
    })
}

/// Copies the app out of disk image `image` to `dir`. It is copied under
/// a temporary name first, so a copy found later is always complete.
fn unpack(image: &Path, dir: &Path) -> io::Result<PathBuf> {
    let mount = dir.join("mount");
    let partial = dir.join(format!("{APP_NAME}.partial"));
    let app = dir.join(APP_NAME);
    let _ = fs::remove_dir_all(&partial);
    fs::create_dir_all(&mount)?;
    run(Command::new("hdiutil")
        .args([
            "attach",
            "-nobrowse",
            "-readonly",
            "-noautoopen",
            "-mountpoint",
        ])
        .arg(&mount)
        .arg(image))?;
    let copied = run(Command::new("ditto")
        .arg(mount.join(APP_NAME))
        .arg(&partial));
    let detached = run(Command::new("hdiutil").arg("detach").arg(&mount));
    copied?;
    detached?;
    let _ = fs::remove_dir(&mount);
    fs::rename(&partial, &app)?;
    Ok(app)
}

/// Puts `new` in place of `bundle` once process `pid` has exited, then opens
/// it if `relaunch`. Runs on its own, so Koi can quit right after.
pub fn install_after_exit(pid: u32, bundle: &Path, new: &Path, relaunch: bool) -> io::Result<()> {
    let old = bundle.with_file_name(format!(".{APP_NAME}.old"));
    Command::new("/bin/sh")
        .args(["-c", SWAP_SCRIPT, "koi-update"])
        .arg(pid.to_string())
        .arg(bundle)
        .arg(new)
        .arg(old)
        .arg(if relaunch { "1" } else { "0" })
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
}

/// SHA-256 of `path` in hex, read with `shasum`.
fn sha256_of(path: &Path) -> io::Result<String> {
    let output = run(Command::new("shasum").args(["-a", "256"]).arg(path))?;
    output
        .split_whitespace()
        .next()
        .map(str::to_owned)
        .ok_or_else(|| io::Error::other("shasum printed nothing"))
}

/// Runs `command`, returning its output, or its error output as the error.
fn run(command: &mut Command) -> io::Result<String> {
    let output = command.output()?;
    if !output.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("koi-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reads_published_checksums() {
        let sums = "aa11  Koi-0.1.2-arm64.dmg\nbb22 *Koi-0.1.2-x86_64.dmg\n";
        assert_eq!(
            checksum_of(sums, "Koi-0.1.2-arm64.dmg").as_deref(),
            Some("aa11")
        );
        assert_eq!(
            checksum_of(sums, "Koi-0.1.2-x86_64.dmg").as_deref(),
            Some("bb22")
        );
        assert_eq!(checksum_of(sums, "Koi-0.1.2.dmg"), None);
    }

    #[test]
    fn finds_the_bundle_of_an_executable() {
        assert_eq!(
            bundle_of(Path::new("/Applications/Koi.app/Contents/MacOS/koi")),
            Some(PathBuf::from("/Applications/Koi.app"))
        );
        assert_eq!(bundle_of(Path::new("/repo/target/debug/koi")), None);
    }

    #[test]
    fn checks_files_against_their_checksum() {
        let dir = temp_dir("sha");
        let file = dir.join("data");
        fs::write(&file, b"koi").unwrap();
        assert_eq!(
            sha256_of(&file).unwrap(),
            "c2fd911484c1e6330523ea32c4094ad1824d2a79fef02837229b4cda03ce14a7"
        );
        assert!(can_replace(&dir.join("Koi.app")));
        assert!(unpacked(&dir).is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn copies_the_app_out_of_a_disk_image() {
        let dir = temp_dir("unpack");
        let source = dir.join("source");
        fs::create_dir_all(source.join(APP_NAME)).unwrap();
        fs::write(source.join(APP_NAME).join("marker"), "inside").unwrap();
        let image = dir.join("Koi.dmg");
        run(Command::new("hdiutil")
            .args([
                "create",
                "-quiet",
                "-volname",
                "Koi",
                "-format",
                "UDZO",
                "-srcfolder",
            ])
            .arg(&source)
            .arg(&image))
        .unwrap();
        let target = dir.join("target");
        fs::create_dir_all(&target).unwrap();
        let app = unpack(&image, &target).unwrap();
        assert_eq!(unpacked(&target), Some(app.clone()));
        assert_eq!(fs::read_to_string(app.join("marker")).unwrap(), "inside");
        assert!(!target.join("mount").exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn swaps_the_app_once_the_process_has_exited() {
        let dir = temp_dir("swap");
        let bundle = dir.join("Koi.app");
        let new = dir.join("new").join("Koi.app");
        fs::create_dir_all(&bundle).unwrap();
        fs::create_dir_all(&new).unwrap();
        fs::write(bundle.join("version"), "old").unwrap();
        fs::write(new.join("version"), "new").unwrap();
        let mut waited = Command::new("sleep").arg("0.3").spawn().unwrap();
        install_after_exit(waited.id(), &bundle, &new, false).unwrap();
        // Not swapped while the process runs.
        assert_eq!(fs::read_to_string(bundle.join("version")).unwrap(), "old");
        waited.wait().unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while fs::read_to_string(bundle.join("version")).ok().as_deref() != Some("new")
            || dir.join(".Koi.app.old").exists()
        {
            assert!(Instant::now() < deadline, "the app was not swapped");
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(!new.exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
