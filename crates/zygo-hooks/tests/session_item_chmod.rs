//! FX-44 review 3 follow-up (PR #280 F4): the mode repair of a `session-item/` that cannot be read (`EACCES`) does not
//! follow a link put in place of the folder after it was checked.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use zygo_core::session_dir::SessionDir;
use zygo_hooks::session_start;

#[test] // a `session-item/` (0300) replaced by a link to a 0755 folder after the check: the link target keeps its mode
fn item_folder_swapped_before_the_mode_repair_is_not_followed() {
    let t = tempfile::tempdir().unwrap();
    let d = SessionDir::new(t.path().join("s"));
    d.create().unwrap();
    let folder = d.root.join("session-item");
    let real = d.root.join("session-item.real");
    let outside = t.path().join("outside");
    std::fs::create_dir(&folder).unwrap();
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o300)).unwrap();
    std::fs::create_dir(&outside).unwrap();
    std::fs::set_permissions(&outside, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(outside.join("keep"), "KEEP").unwrap();
    let (f, r, o) = (folder.clone(), real.clone(), outside.clone());
    session_start::testing::set_before_chmod(
        &folder,
        Some(std::sync::Arc::new(move || {
            std::fs::rename(&f, &r).unwrap();
            std::os::unix::fs::symlink(&o, &f).unwrap();
        })),
    );
    let got = session_start::fixed_item(&d, "ses_A", &mut || Some("BUILT".into()));
    session_start::testing::set_before_chmod(&folder, None);
    assert_eq!(got.as_deref(), Some("BUILT"));
    assert!(std::fs::symlink_metadata(&folder).unwrap().file_type().is_symlink(), "the swap ran");
    assert_eq!(std::fs::metadata(&outside).unwrap().permissions().mode() & 0o777, 0o755, "the link target keeps its mode");
    let names: Vec<_> = std::fs::read_dir(&outside).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(names, [std::ffi::OsString::from("keep")], "nothing is stored in the link target");
    assert_eq!(std::fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o300, "the moved folder is not changed");
    std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(std::fs::read_dir(&real).unwrap().count(), 0, "nothing is stored in the moved folder");
}
