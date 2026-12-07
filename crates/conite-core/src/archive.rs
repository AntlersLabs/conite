//! Safe extraction helpers for managed service and runtime downloads.

use std::fs;
use std::io;
use std::path::Path;

use zip::ZipArchive;

/// Extract a ZIP into `destination`, rejecting entries that escape it and capping the
/// uncompressed size at 4 GB.
pub(crate) fn extract_zip(archive: &Path, destination: &Path) -> Result<(), String> {
    let file = fs::File::open(archive)
        .map_err(|error| format!("Couldn't open the downloaded archive: {error}"))?;
    let mut zip = ZipArchive::new(file)
        .map_err(|error| format!("The downloaded archive isn't a valid ZIP: {error}"))?;
    fs::create_dir_all(destination)
        .map_err(|error| format!("Couldn't create {}: {error}", destination.display()))?;
    let mut unpacked = 0u64;
    for index in 0..zip.len() {
        let mut entry = zip
            .by_index(index)
            .map_err(|error| format!("The archive entry couldn't be read: {error}"))?;
        unpacked = unpacked.saturating_add(entry.size());
        if unpacked > 4 * 1024 * 1024 * 1024 {
            return Err("The archive expands to more than 4 GB; refusing it.".to_owned());
        }
        let Some(relative) = entry.enclosed_name() else {
            continue;
        };
        let path = destination.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(&path)
                .map_err(|error| format!("Couldn't create {}: {error}", path.display()))?;
            continue;
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("Couldn't create {}: {error}", parent.display()))?;
        }
        let mut output = fs::File::create(&path)
            .map_err(|error| format!("Couldn't write {}: {error}", path.display()))?;
        io::copy(&mut entry, &mut output)
            .map_err(|error| format!("Couldn't extract {}: {error}", path.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            if let Some(mode) = entry.unix_mode() {
                let _ = fs::set_permissions(&path, fs::Permissions::from_mode(mode));
            }
        }
    }
    Ok(())
}

/// Extract a tar.gz. `unpack_in` refuses paths that escape the destination and preserves
/// Unix modes, which matters for the PHP and Composer binaries.
pub(crate) fn extract_tar_gz(archive: &Path, destination: &Path) -> Result<(), String> {
    let file = fs::File::open(archive)
        .map_err(|error| format!("Couldn't open the downloaded archive: {error}"))?;
    let decoder = flate2::read::GzDecoder::new(file);
    extract_tar(tar::Archive::new(decoder), destination)
}

/// Extract a tar.xz, used by the official Node.js Linux archives.
#[cfg(unix)]
pub(crate) fn extract_tar_xz(archive: &Path, destination: &Path) -> Result<(), String> {
    let file = fs::File::open(archive)
        .map_err(|error| format!("Couldn't open the downloaded archive: {error}"))?;
    let decoder = xz2::read::XzDecoder::new(file);
    extract_tar(tar::Archive::new(decoder), destination)
}

fn extract_tar<R: io::Read>(mut tar: tar::Archive<R>, destination: &Path) -> Result<(), String> {
    fs::create_dir_all(destination)
        .map_err(|error| format!("Couldn't create {}: {error}", destination.display()))?;
    for entry in tar
        .entries()
        .map_err(|error| format!("The archive couldn't be read: {error}"))?
    {
        let mut entry = entry.map_err(|error| format!("The archive is damaged: {error}"))?;
        let unpacked = entry
            .unpack_in(destination)
            .map_err(|error| format!("Couldn't extract the archive: {error}"))?;
        if !unpacked {
            return Err("The archive contains a path outside its folder.".to_owned());
        }
    }
    Ok(())
}
