//! Zero-overhead cross-platform inline bloat classifier and CoreSimulator display-name resolver.

use std::path::Path;

/// Canonical rebuildable bloat / high-impact folder categories.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum BloatKind {
    NodeModules = 1,
    RustBuild = 2,
    WebBuild = 3,
    PythonEnv = 4,
    GoCache = 5,
    JavaBuild = 6,
    FlutterBuild = 7,
    CppBuild = 8,
    Terraform = 9,
    PackageCache = 10,
    Xcode = 11,
    AiModels = 12,
    AppCache = 13,
    Trash = 14,
    GitWorktree = 15,
}

impl BloatKind {
    pub const ALL: [BloatKind; 15] = [
        Self::NodeModules,
        Self::RustBuild,
        Self::WebBuild,
        Self::PythonEnv,
        Self::GoCache,
        Self::JavaBuild,
        Self::FlutterBuild,
        Self::CppBuild,
        Self::Terraform,
        Self::PackageCache,
        Self::Xcode,
        Self::AiModels,
        Self::AppCache,
        Self::Trash,
        Self::GitWorktree,
    ];

    pub fn from_u8(v: u8) -> Option<Self> {
        Self::ALL.iter().copied().find(|k| *k as u8 == v)
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::NodeModules => "node_modules",
            Self::RustBuild => "rust_build",
            Self::WebBuild => "web_build",
            Self::PythonEnv => "python_env",
            Self::GoCache => "go_cache",
            Self::JavaBuild => "java_build",
            Self::FlutterBuild => "flutter_build",
            Self::CppBuild => "cpp_build",
            Self::Terraform => "terraform",
            Self::PackageCache => "package_cache",
            Self::Xcode => "xcode",
            Self::AiModels => "ai_models",
            Self::AppCache => "app_cache",
            Self::Trash => "trash",
            Self::GitWorktree => "git_worktree",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::NodeModules => "node_modules",
            Self::RustBuild => "Rust builds",
            Self::WebBuild => "Web builds",
            Self::PythonEnv => "Python envs",
            Self::GoCache => "Go caches",
            Self::JavaBuild => "Java builds",
            Self::FlutterBuild => "Flutter builds",
            Self::CppBuild => "CMake builds",
            Self::Terraform => "Terraform",
            Self::PackageCache => "Package downloads",
            Self::Xcode => "Xcode",
            Self::AiModels => "AI models",
            Self::AppCache => "App caches",
            Self::Trash => "Trash",
            Self::GitWorktree => "Git worktrees",
        }
    }

    pub fn remedy(self) -> &'static str {
        match self {
            Self::NodeModules => "Reinstalls with npm/pnpm/yarn install",
            Self::RustBuild => "Rebuilds with cargo build",
            Self::WebBuild => "Rebuilds with your next web build",
            Self::PythonEnv => "Recreates with a new virtualenv",
            Self::GoCache => "Rebuilds with go build",
            Self::JavaBuild => "Rebuilds with Gradle or Maven",
            Self::FlutterBuild => "Rebuilds with flutter build",
            Self::CppBuild => "Rebuilds with cmake",
            Self::Terraform => "Restores with terraform init",
            Self::PackageCache => "Redownloads on next package install",
            Self::Xcode => "Xcode rebuilds this automatically when needed",
            Self::AiModels => "Redownloads the model on next local run",
            Self::AppCache => "The app rebuilds this cache automatically",
            Self::Trash => "Empty the Trash / Recycle Bin to reclaim space",
            Self::GitWorktree => "Inspect local changes and upstream state before removing",
        }
    }

    /// Whether staging directly to OS Trash / Recycle Bin is allowed.
    pub fn can_trash(self) -> bool {
        !matches!(self, Self::Trash | Self::GitWorktree)
    }

    /// Bitmask value used by `NodeFilter.bloat_kinds`.
    pub fn bit(self) -> u32 {
        1u32 << (self as u32)
    }
}

/// Marker bitmask gathered while listing a directory's immediate entries.
pub const MARK_GIT: u16 = 1 << 0;
pub const MARK_CARGO: u16 = 1 << 1;
pub const MARK_PACKAGE_JSON: u16 = 1 << 2;
pub const MARK_VENV_CFG: u16 = 1 << 3;
pub const MARK_CACHE_TAG: u16 = 1 << 4;
pub const MARK_PUBSPEC: u16 = 1 << 5;
pub const MARK_GRADLE: u16 = 1 << 6;
pub const MARK_MAVEN: u16 = 1 << 7;
pub const MARK_PODFILE: u16 = 1 << 8;
pub const MARK_CMAKE_CACHE: u16 = 1 << 9;
pub const MARK_DOTNET_PROJ: u16 = 1 << 10;

pub const CACHEDIR_TAG_SIGNATURE: &str = "Signature: 8a477f597d28d172789f06886806bc55";

/// Cheap length-switched marker check for immediate children of a directory.
#[inline]
pub fn marker_for_entry(name: &[u8], is_regular: bool) -> u16 {
    match name.len() {
        4 => {
            if name.eq_ignore_ascii_case(b".git") {
                MARK_GIT
            } else {
                0
            }
        }
        7 => {
            if name == b"pom.xml" {
                MARK_MAVEN
            } else if name == b"Podfile" {
                MARK_PODFILE
            } else {
                0
            }
        }
        10 => {
            if name == b"Cargo.toml" && is_regular {
                MARK_CARGO
            } else if name == b"pyvenv.cfg" && is_regular {
                MARK_VENV_CFG
            } else {
                0
            }
        }
        12 => {
            if name == b"package.json" {
                MARK_PACKAGE_JSON
            } else if name == b"pubspec.yaml" {
                MARK_PUBSPEC
            } else if name == b"CACHEDIR.TAG" && is_regular {
                MARK_CACHE_TAG
            } else if name == b"build.gradle" {
                MARK_GRADLE
            } else {
                0
            }
        }
        14 => {
            if name == b"CMakeCache.txt" {
                MARK_CMAKE_CACHE
            } else {
                0
            }
        }
        16 => {
            if name == b"build.gradle.kts" {
                MARK_GRADLE
            } else {
                0
            }
        }
        _ => {
            if is_regular
                && (name.ends_with(b".csproj")
                    || name.ends_with(b".fsproj")
                    || name.ends_with(b".sln"))
            {
                MARK_DOTNET_PROJ
            } else {
                0
            }
        }
    }
}

/// Verifies that a `CACHEDIR.TAG` file starts with the canonical signature and names
/// a known build tool (Cargo or Swift Package Manager) rather than a backup-exclusion tool.
pub fn has_verified_build_cachedir_tag(dir: &Path) -> bool {
    let tag_path = dir.join("CACHEDIR.TAG");
    let Ok(meta) = std::fs::symlink_metadata(&tag_path) else {
        return false;
    };
    if !meta.file_type().is_file() || meta.file_type().is_symlink() {
        return false;
    }
    use std::io::Read;
    let Ok(mut file) = std::fs::File::open(&tag_path) else {
        return false;
    };
    let mut buf = [0u8; 1024];
    let n = file.read(&mut buf).unwrap_or(0);
    if n == 0 {
        return false;
    }
    let text = String::from_utf8_lossy(&buf[..n]);
    text.starts_with(CACHEDIR_TAG_SIGNATURE)
        && (text.contains("created by cargo") || text.contains("Swift Package Manager"))
}

/// Returns whether projects are allowed to live inside `name`.
pub fn holds_projects(name: &str, own_marks: u16, parent_allows: bool) -> bool {
    if (own_marks & MARK_GIT) != 0 {
        return true;
    }
    if !parent_allows {
        return false;
    }
    let low = name.to_ascii_lowercase();
    if low.starts_with('.') || low.ends_with(".app") {
        return false;
    }
    !matches!(
        low.as_str(),
        "library"
            | "system"
            | "extensions"
            | "node_modules"
            | "appdata"
            | "windows"
            | "program files"
            | "program files (x86)"
            | "programdata"
            | "usr"
            | "bin"
            | "sbin"
    )
}

/// Classifies a directory using its name, parent/grandparent names, child/sibling markers,
/// and whether it sits inside a project-safe subtree (and is not a cloud placeholder).
pub fn classify_folder(
    name: &str,
    parent: &str,
    grand: &str,
    own: u16,
    beside: u16,
    in_project_tree: bool,
    is_cloud_placeholder: bool,
) -> Option<BloatKind> {
    if is_cloud_placeholder {
        return None;
    }
    let n = name.to_ascii_lowercase();
    let p = parent.to_ascii_lowercase();
    let g = grand.to_ascii_lowercase();

    // Cross-platform well-known package/Go caches.
    if (n == "packages" && p == ".nuget")
        || (n == "_cacache" && (p == "npm-cache" || p == ".npm"))
        || (n == "store" && p == "pnpm")
        || n == ".pnpm-store"
        || (n == "cache" && p == "install" && g == ".bun")
        || n == ".pub-cache"
    {
        return Some(BloatKind::PackageCache);
    }
    if (n == "go-build" && (p == "local" || p == "caches" || p == ".cache"))
        || (n == "mod" && p == "pkg" && g == "go")
    {
        return Some(BloatKind::GoCache);
    }
    if (n == "registry" || n == "git") && p == ".cargo" {
        return Some(BloatKind::PackageCache);
    }
    if (n == "caches" && p == ".gradle") || (n == "repository" && p == ".m2") {
        return Some(BloatKind::JavaBuild);
    }

    // Local AI model caches.
    if (n == "models" && (p == ".ollama" || p == ".lmstudio"))
        || (n == "huggingface" && p == ".cache")
        || (n == "whisper" && p == ".cache")
    {
        return Some(BloatKind::AiModels);
    }

    // Xcode derived/simulator caches.
    if (n == "deriveddata" && p == "xcode")
        || (n == "ios devicesupport" && p == "xcode")
        || (n == "caches" && p == "coresimulator")
    {
        return Some(BloatKind::Xcode);
    }

    // Project-local build outputs (never matched inside .app, Library, Program Files, etc.).
    if in_project_tree {
        if n == "node_modules" && (beside & MARK_PACKAGE_JSON) != 0 {
            return Some(BloatKind::NodeModules);
        }
        if n == "target" && (beside & MARK_CARGO) != 0 {
            return Some(BloatKind::RustBuild);
        }
        if (n == "build" && (beside & MARK_PUBSPEC) != 0) || n == ".dart_tool" {
            return Some(BloatKind::FlutterBuild);
        }
        if (n == "build" && (beside & MARK_GRADLE) != 0)
            || (n == "target" && (beside & MARK_MAVEN) != 0)
            || (n == ".gradle" && (beside & (MARK_GIT | MARK_GRADLE)) != 0)
        {
            return Some(BloatKind::JavaBuild);
        }
        if n == "pods" && (beside & MARK_PODFILE) != 0 {
            return Some(BloatKind::Xcode);
        }
        if (own & MARK_CMAKE_CACHE) != 0
            && (own & (MARK_GIT | MARK_PACKAGE_JSON | MARK_CARGO)) == 0
        {
            return Some(BloatKind::CppBuild);
        }
        if matches!(
            n.as_str(),
            ".next" | ".nuxt" | ".output" | ".turbo" | ".svelte-kit" | ".parcel-cache" | ".angular" | ".astro" | ".expo"
        ) {
            return Some(BloatKind::WebBuild);
        }
        if (own & MARK_VENV_CFG) != 0
            || matches!(
                n.as_str(),
                "__pycache__" | ".mypy_cache" | ".pytest_cache" | ".ruff_cache" | ".tox" | ".nox"
            )
        {
            return Some(BloatKind::PythonEnv);
        }
        if n == ".terraform" || n == ".terragrunt-cache" {
            return Some(BloatKind::Terraform);
        }
    }

    // Trash / Recycle Bin.
    if (n == ".trash" && g == "users") || n == "$recycle.bin" {
        return Some(BloatKind::Trash);
    }

    // OS app caches (macOS Library/Caches, Linux ~/.cache, Flatpak ~/.var/app/*/cache).
    if (p == "caches" && g == "library") || p == ".cache" || (n == "cache" && g == "app") {
        if matches!(
            n.as_str(),
            "homebrew" | "pnpm" | "yarn" | "pip" | "uv" | "node-gyp" | "ms-playwright"
        ) {
            return Some(BloatKind::PackageCache);
        }
        return Some(BloatKind::AppCache);
    }

    if matches!(
        n.as_str(),
        "code cache" | "gpucache" | "cache_data" | "cacheddata" | "cachestorage"
    ) {
        return Some(BloatKind::AppCache);
    }

    None
}

/// Resolves a macOS CoreSimulator UUID device folder into `"<Name> (<Runtime>)"`.
#[cfg(target_os = "macos")]
pub fn resolve_simulator_display_name(device_dir: &Path) -> Option<String> {
    let plist_path = device_dir.join("device.plist");
    let meta = std::fs::symlink_metadata(&plist_path).ok()?;
    if meta.file_type().is_symlink() || meta.len() > 64 * 1024 {
        return None;
    }
    let dict = crate::system::plist::read_plist_keys(&plist_path, &["name", "runtime"])?;
    let name = crate::system::plist::get_str(&dict, "name")?;
    let runtime_raw = crate::system::plist::get_str(&dict, "runtime").unwrap_or_default();
    if let Some(rest) = runtime_raw.strip_prefix("com.apple.CoreSimulator.SimRuntime.") {
        if let Some((plat, ver)) = rest.split_once('-') {
            let plat_label = if plat == "xrOS" { "visionOS" } else { plat };
            return Some(format!("{name} ({plat_label} {})", ver.replace('-', ".")));
        }
    }
    Some(name)
}

#[cfg(not(target_os = "macos"))]
pub fn resolve_simulator_display_name(_device_dir: &Path) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_project_bloat_and_protects_bundles() {
        assert_eq!(
            classify_folder("node_modules", "web", "Projects", 0, MARK_PACKAGE_JSON, true, false),
            Some(BloatKind::NodeModules)
        );
        assert_eq!(
            classify_folder("node_modules", "app", "MyApp.app", 0, MARK_PACKAGE_JSON, false, false),
            None
        );
        assert_eq!(
            classify_folder("target", "crate", "Projects", 0, MARK_CARGO, true, false),
            Some(BloatKind::RustBuild)
        );
        assert_eq!(
            classify_folder("target", "notes", "Documents", 0, 0, true, false),
            None
        );
        assert_eq!(
            classify_folder("models", ".ollama", "user", 0, 0, false, false),
            Some(BloatKind::AiModels)
        );
        assert_eq!(
            classify_folder("node_modules", "web", "OneDrive", 0, MARK_PACKAGE_JSON, true, true),
            None
        );
    }

    #[test]
    fn cachedir_tag_requires_build_tool_writer() {
        let base = std::env::temp_dir().join(format!("dd_cachedir_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let backup_dir = base.join("backups");
        let cargo_dir = base.join("cargo_target");
        std::fs::create_dir_all(&backup_dir).unwrap();
        std::fs::create_dir_all(&cargo_dir).unwrap();

        std::fs::write(
            backup_dir.join("CACHEDIR.TAG"),
            format!("{CACHEDIR_TAG_SIGNATURE}\n# This file is a cache directory tag created by restic.\n"),
        )
        .unwrap();
        std::fs::write(
            cargo_dir.join("CACHEDIR.TAG"),
            format!("{CACHEDIR_TAG_SIGNATURE}\n# This file is a cache directory tag created by cargo.\n"),
        )
        .unwrap();

        assert!(!has_verified_build_cachedir_tag(&backup_dir));
        assert!(has_verified_build_cachedir_tag(&cargo_dir));
        let _ = std::fs::remove_dir_all(&base);
    }
}
