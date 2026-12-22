//! Delegates directly to `scanner_core::platform::trash` for FreeDesktop Trash Spec 1.0
//! (percent-encoded `Path=`, atomic `.trashinfo`, and cross-mount `.Trash-$UID` fallback).

use std::io;
use std::path::Path;

pub fn move_to_trash(path: &Path) -> io::Result<()> {
    match scanner_core::platform::trash::move_to_trash(path, None) {
        scanner_core::platform::trash::TrashOutcome::Ok => Ok(()),
        scanner_core::platform::trash::TrashOutcome::Locked => Err(io::Error::other("Item is in use")),
        scanner_core::platform::trash::TrashOutcome::Denied => {
            Err(io::Error::new(io::ErrorKind::PermissionDenied, "Permission denied"))
        }
        scanner_core::platform::trash::TrashOutcome::Blocked => {
            Err(io::Error::new(io::ErrorKind::PermissionDenied, "Blocked for safety"))
        }
        scanner_core::platform::trash::TrashOutcome::Gone => {
            Err(io::Error::new(io::ErrorKind::NotFound, "Item already gone"))
        }
        scanner_core::platform::trash::TrashOutcome::Failed => {
            Err(io::Error::other("Could not move item to Trash"))
        }
    }
}
