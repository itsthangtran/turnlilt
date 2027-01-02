use std::path::{Path, PathBuf};

use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSArray, NSString, NSURL};

/// Selects a file of a project in the Finder and never opens it, because that could run it. Returns
/// whether the file is there. Nothing outside `folder` is ever shown.
pub fn show_in_finder(folder: &Path, file: &Path) -> bool {
    let Some(path) = file_below(folder, file) else {
        return false;
    };
    let Some(path) = path.to_str() else {
        return false;
    };
    let url = NSURL::fileURLWithPath(&NSString::from_str(path));
    NSWorkspace::sharedWorkspace()
        .activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[url]));
    true
}

fn file_below(folder: &Path, file: &Path) -> Option<PathBuf> {
    let folder = folder.canonicalize().ok()?;
    let path = folder.join(file).canonicalize().ok()?;
    (path.starts_with(&folder) && path.is_file()).then_some(path)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;

    use super::*;

    #[test]
    fn only_a_file_below_the_project_can_be_shown() {
        let place = tempfile::tempdir().unwrap();
        let (project, secret) = (place.path().join("project"), place.path().join("secret"));
        fs::create_dir_all(project.join("src")).unwrap();
        fs::write(project.join("src/notify.ts"), "x").unwrap();
        fs::write(&secret, "x").unwrap();
        symlink(&secret, project.join("link")).unwrap();
        fs::create_dir(place.path().join("project-two")).unwrap();
        fs::write(place.path().join("project-two/a"), "x").unwrap();

        let shown = file_below(&project, Path::new("src/notify.ts"));
        let expected = project.canonicalize().unwrap().join("src/notify.ts");
        assert_eq!(shown, Some(expected));
        for refused in ["../secret", "link", "../project-two/a", "src", "gone.ts"] {
            assert_eq!(file_below(&project, Path::new(refused)), None, "{refused}");
        }
        assert_eq!(file_below(&project, &secret), None, "an absolute path");
    }
}
