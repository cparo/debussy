//! The crate tiers and dependency rules of `docs/architecture/crates.md` "Dependency rules",
//! checked against `cargo metadata`. A new crate gets a row in [`CRATES`] when it is created.

use std::path::Path;

use anyhow::Result;

use crate::metadata::{self, DependencyKind, Package};
use crate::repo::Problem;

/// The kind of a workspace crate, as in the crate map of `docs/architecture/crates.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    RealtimeCore,
    Core,
    Io,
    Platform,
    Ui,
    Binary,
    TestSupport,
    Tooling,
}

impl Kind {
    /// The position in the tier order, earliest first; `None` for kinds outside it.
    fn tier(self) -> Option<u8> {
        match self {
            Kind::RealtimeCore => Some(0),
            Kind::Core => Some(1),
            Kind::Io => Some(2),
            Kind::Platform | Kind::Ui => Some(3),
            Kind::Binary => Some(4),
            Kind::TestSupport | Kind::Tooling => None,
        }
    }

    fn describe(self) -> &'static str {
        match self {
            Kind::RealtimeCore => "real-time core",
            Kind::Core => "core",
            Kind::Io => "I/O",
            Kind::Platform => "platform",
            Kind::Ui => "UI",
            Kind::Binary => "binary",
            Kind::TestSupport => "test support",
            Kind::Tooling => "tooling",
        }
    }
}

/// Every workspace crate and its kind, as in the crate map.
const CRATES: &[(&str, Kind)] = &[
    ("audio_buffers", Kind::RealtimeCore),
    ("dsp", Kind::RealtimeCore),
    ("modulation", Kind::RealtimeCore),
    ("midi", Kind::RealtimeCore),
    ("audio_effects", Kind::RealtimeCore),
    ("instruments", Kind::RealtimeCore),
    ("signal_graph", Kind::RealtimeCore),
    ("audio_engine", Kind::RealtimeCore),
    ("audio_analysis", Kind::Core),
    ("engine_bridge", Kind::Core),
    ("project_model", Kind::Core),
    ("wav_files", Kind::Core),
    ("platform_interfaces", Kind::Core),
    ("disk_streaming", Kind::Io),
    ("project_storage", Kind::Io),
    ("import_export", Kind::Io),
    ("macos_platform", Kind::Platform),
    ("windows_platform", Kind::Platform),
    ("debussy_ui", Kind::Ui),
    ("debussy", Kind::Binary),
    ("realtime_guard", Kind::TestSupport),
    ("xtask", Kind::Tooling),
];

/// What is particular to a crate of [`Kind::Platform`]. Only these crates may hold
/// platform-specific code (ADR-0189).
struct Platform {
    /// The crate.
    name: &'static str,
    /// The target [`BINARY_CRATE`] depends on it for, as its `Cargo.toml` writes it.
    target: &'static str,
    /// Name prefixes of the third-party crates that only platform crates naming them here may
    /// depend on.
    bindings: &'static [&'static str],
}

/// Every platform crate.
const PLATFORMS: &[Platform] = &[
    Platform {
        name: "macos_platform",
        target: "cfg(target_os = \"macos\")",
        bindings: &["cpal", "objc2"],
    },
    Platform {
        name: "windows_platform",
        target: "cfg(target_os = \"windows\")",
        bindings: &["cpal", "windows"],
    },
];
/// The only crate that may depend on a platform crate.
const BINARY_CRATE: &str = "debussy";
/// The only file of [`BINARY_CRATE`] that may name a platform crate.
const BINARY_PLATFORM_MODULE: &str = "src/platform.rs";
/// The UI crate, which must not depend on I/O or platform crates.
const UI_CRATE: &str = "debussy_ui";
/// The test-support crate, usable only as a dev-dependency.
const GUARD_CRATE: &str = "realtime_guard";
/// Crates allowed to contain `unsafe` code anywhere.
const UNSAFE_ALLOWED: &[&str] = &[GUARD_CRATE];
/// The one third-party crate a real-time core crate may depend on.
const REALTIME_THIRD_PARTY: &str = "thiserror";
/// The attribute every crate outside [`UNSAFE_ALLOWED`] and [`SCOPED_UNSAFE`] must carry in its
/// root.
const FORBID_UNSAFE: &str = "#![forbid(unsafe_code)]";
/// The attribute a crate in [`SCOPED_UNSAFE`] carries in its root instead.
const DENY_UNSAFE: &str = "#![deny(unsafe_code)]";
/// Crates allowed `unsafe` in one module and its submodules only, and that module's path without
/// `.rs` (ADR-0028, ADR-0051, ADR-0191).
const SCOPED_UNSAFE: &[(&str, &str)] = &[
    ("audio_buffers", "src/queue"),
    ("macos_platform", "src/sys"),
    ("windows_platform", "src/sys"),
];

fn kind_of(name: &str) -> Option<Kind> {
    CRATES.iter().find(|(n, _)| *n == name).map(|(_, k)| *k)
}

/// Whether `source` has `word` outside its comments. A word is a run of letters, digits and `_`.
fn names(source: &str, word: &str) -> bool {
    source.lines().any(|line| {
        line.split("//")
            .next()
            .unwrap_or_default()
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .any(|w| w == word)
    })
}

/// Whether `source` has `unsafe` code, or an attribute that stops the lint against it.
fn opts_in_to_unsafe(source: &str) -> bool {
    names(source, "unsafe")
        || source.lines().any(|line| {
            let code = line.split("//").next().unwrap_or_default();
            names(code, "unsafe_code") && ["allow", "expect", "warn"].iter().any(|w| names(code, w))
        })
}

/// Reports each Rust file of `package` that breaks the rules on where `unsafe` code and the names
/// of platform crates may be.
fn check_sources(
    package: &Package,
    files: &[String],
    read: &dyn Fn(&str) -> Result<String>,
) -> Result<Vec<Problem>> {
    let mut problems = Vec::new();
    let scoped = SCOPED_UNSAFE.iter().find(|(name, _)| *name == package.name);
    let is_binary = package.name == BINARY_CRATE;
    if scoped.is_none() && !is_binary {
        return Ok(problems);
    }
    let prefix = format!("{}/", package.dir());
    for file in files {
        let Some(path) = file.strip_prefix(&prefix).filter(|p| p.ends_with(".rs")) else {
            continue;
        };
        if let Some((_, module)) = scoped
            && path != format!("{module}.rs")
            && !path.starts_with(&format!("{module}/"))
            && opts_in_to_unsafe(&read(file)?)
        {
            problems.push(Problem::in_file(
                file,
                format!("only {prefix}{module} may have or allow unsafe code in this crate"),
            ));
        }
        if is_binary && path != BINARY_PLATFORM_MODULE {
            let source = read(file)?;
            for platform in PLATFORMS.iter().filter(|p| names(&source, p.name)) {
                problems.push(Problem::in_file(
                    file,
                    format!(
                        "names `{}`: only {prefix}{BINARY_PLATFORM_MODULE} may name a platform \
                         crate (docs/architecture/crates.md \"Dependency rules\")",
                        platform.name
                    ),
                ));
            }
        }
    }
    Ok(problems)
}

/// Reports every breach of the crate rules in the workspace at `root`.
pub fn check(root: &Path, files: &[String]) -> Result<Vec<Problem>> {
    let packages = metadata::read(root)?;
    let version = crate::bundle::version(root)?;
    check_packages(&packages, &version, files, &|rel| {
        crate::repo::read(root, rel)
    })
}

/// Reports every breach of the crate rules by `packages`. `version` is the workspace version,
/// `files` lists the repository's files and `read` returns one of them.
fn check_packages(
    packages: &[Package],
    version: &str,
    files: &[String],
    read: &dyn Fn(&str) -> Result<String>,
) -> Result<Vec<Problem>> {
    let mut problems = Vec::new();
    let mut in_sources = Vec::new();
    for package in packages {
        let mut report = |message: String| {
            problems.push(Problem::in_file(&package.manifest, message));
        };
        let Some(kind) = kind_of(&package.name) else {
            report(format!(
                "crate `{}` is not in the crate table in crates/xtask/src/crate_rules.rs: \
                 add it with its kind from docs/architecture/crates.md \"Crate map\"",
                package.name
            ));
            continue;
        };

        if package.version != version {
            report(format!(
                "version {} differs from the workspace version {version}: set \
                 `version.workspace = true` (docs/architecture/platform.md \"Releases\")",
                package.version
            ));
        }

        if kind == Kind::RealtimeCore {
            let clippy = format!("{}/clippy.toml", package.dir());
            if !files.contains(&clippy) {
                report(format!(
                    "real-time core crate has no {clippy}: see docs/architecture/engine.md \
                     \"Real-time thread\""
                ));
            }
        }

        let scoped = SCOPED_UNSAFE.iter().find(|(name, _)| *name == package.name);
        if !UNSAFE_ALLOWED.contains(&package.name.as_str()) {
            // A scoped crate may also forbid `unsafe` outright, which is stricter.
            let accepted: &[&str] = if scoped.is_some() {
                &[DENY_UNSAFE, FORBID_UNSAFE]
            } else {
                &[FORBID_UNSAFE]
            };
            let required = accepted[0];
            let has_attribute = match &package.root_source {
                Some(source) => read(source)?.lines().any(|l| accepted.contains(&l.trim())),
                None => false,
            };
            if !has_attribute {
                report(format!(
                    "crate root must contain `{required}`: only {} may contain unsafe code \
                     (docs/architecture/crates.md \"Dependency rules\")",
                    UNSAFE_ALLOWED
                        .iter()
                        .copied()
                        .chain(SCOPED_UNSAFE.iter().map(|(name, _)| *name))
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
        }
        in_sources.extend(check_sources(package, files, read)?);

        for dep in &package.dependencies {
            if dep.third_party {
                if kind == Kind::RealtimeCore && dep.name != REALTIME_THIRD_PARTY {
                    report(format!(
                        "real-time core crate depends on third-party `{}`: only \
                         `{REALTIME_THIRD_PARTY}` is allowed",
                        dep.name
                    ));
                }
                let binds = |p: &&Platform| p.bindings.iter().any(|b| dep.name.starts_with(b));
                let owners: Vec<&str> = PLATFORMS.iter().filter(binds).map(|p| p.name).collect();
                if !owners.is_empty() && !owners.contains(&package.name.as_str()) {
                    report(format!(
                        "depends on `{}`: only `{}` may",
                        dep.name,
                        owners.join("` and `")
                    ));
                }
                continue;
            }
            let Some(dep_kind) = kind_of(&dep.name) else {
                // Reported as an unlisted crate when that crate itself is checked.
                continue;
            };
            if dep.name == GUARD_CRATE {
                if dep.kind != DependencyKind::Dev {
                    report(format!(
                        "`{GUARD_CRATE}` may be used only in [dev-dependencies]"
                    ));
                }
                continue;
            }
            if let Some(tier) = kind.tier() {
                match dep_kind.tier() {
                    Some(dep_tier) if dep_tier <= tier => {}
                    _ => report(format!(
                        "{} crate depends on {} crate `{}`: a crate may depend only on its own \
                         tier or an earlier one",
                        kind.describe(),
                        dep_kind.describe(),
                        dep.name
                    )),
                }
            }
            if let Some(platform) = PLATFORMS.iter().find(|p| p.name == dep.name) {
                if package.name != BINARY_CRATE {
                    report(format!(
                        "depends on `{}`: only `{BINARY_CRATE}` may",
                        platform.name
                    ));
                } else if dep.target.as_deref() != Some(platform.target) {
                    report(format!(
                        "depends on `{}` for {}: it must be in \
                         [target.'{}'.dependencies]",
                        platform.name,
                        dep.target.as_deref().unwrap_or("every target"),
                        platform.target
                    ));
                }
            }
            if package.name == UI_CRATE && matches!(dep_kind, Kind::Io | Kind::Platform) {
                report(format!(
                    "`{UI_CRATE}` depends on {} crate `{}`: it must reach I/O and platform \
                     crates through interfaces `{BINARY_CRATE}` supplies",
                    dep_kind.describe(),
                    dep.name
                ));
            }
        }
    }
    problems.extend(in_sources);
    Ok(problems)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata::Dependency;
    use std::error::Error;

    fn dep(name: &str, kind: DependencyKind, third_party: bool) -> Dependency {
        Dependency {
            name: name.into(),
            kind,
            third_party,
            target: None,
        }
    }

    /// [`BINARY_CRATE`]'s dependency on a platform crate, for `target`.
    fn on_platform(name: &str, target: Option<&str>) -> Dependency {
        Dependency {
            target: target.map(str::to_owned),
            ..workspace(name, DependencyKind::Normal)
        }
    }

    const MAC: &str = "macos_platform";
    const WINDOWS: &str = "windows_platform";

    fn workspace(name: &str, kind: DependencyKind) -> Dependency {
        dep(name, kind, false)
    }

    fn registry(name: &str) -> Dependency {
        dep(name, DependencyKind::Normal, true)
    }

    /// The workspace version in these tests.
    const VERSION: &str = "0.1.0";

    fn package(name: &str, dependencies: Vec<Dependency>) -> Package {
        Package {
            name: name.into(),
            version: VERSION.into(),
            manifest: format!("crates/{name}/Cargo.toml"),
            root_source: Some(format!("crates/{name}/src/lib.rs")),
            dependencies,
        }
    }

    /// Checks `packages` in a repository where every real-time core crate has a `clippy.toml`
    /// and every crate root forbids `unsafe`; returns the problem messages.
    fn messages(packages: &[Package]) -> Result<Vec<String>, Box<dyn Error>> {
        let files: Vec<String> = packages
            .iter()
            .map(|p| format!("{}/clippy.toml", p.dir()))
            .collect();
        let read = |_: &str| Ok(format!("//! Docs.\n\n{FORBID_UNSAFE}\n"));
        Ok(check_packages(packages, VERSION, &files, &read)?
            .into_iter()
            .map(|p| p.message)
            .collect())
    }

    fn assert_one(packages: &[Package], needle: &str) -> Result<(), Box<dyn Error>> {
        let found = messages(packages)?;
        if found.len() == 1 && found[0].contains(needle) {
            Ok(())
        } else {
            Err(format!("expected one problem containing {needle:?}, got {found:?}").into())
        }
    }

    #[test]
    fn test_check_packages_accepts_valid_workspace() -> Result<(), Box<dyn Error>> {
        let found = messages(&[
            package(
                "dsp",
                vec![
                    registry("thiserror"),
                    workspace("audio_buffers", DependencyKind::Normal),
                ],
            ),
            package(
                "audio_buffers",
                vec![workspace(GUARD_CRATE, DependencyKind::Dev)],
            ),
            package("wav_files", vec![workspace("dsp", DependencyKind::Normal)]),
            package(
                MAC,
                vec![
                    registry("cpal"),
                    registry("objc2-audio-toolbox"),
                    workspace("audio_buffers", DependencyKind::Normal),
                ],
            ),
            package(WINDOWS, vec![registry("cpal"), registry("windows")]),
            package(
                BINARY_CRATE,
                vec![
                    on_platform(MAC, Some("cfg(target_os = \"macos\")")),
                    on_platform(WINDOWS, Some("cfg(target_os = \"windows\")")),
                    workspace(UI_CRATE, DependencyKind::Normal),
                ],
            ),
            package(
                UI_CRATE,
                vec![
                    workspace("project_model", DependencyKind::Normal),
                    registry("iced"),
                ],
            ),
            package("xtask", vec![registry("anyhow")]),
        ])?;
        assert_eq!(found, Vec::<String>::new());
        Ok(())
    }

    #[test]
    fn test_check_packages_reports_later_tier_dependency() -> Result<(), Box<dyn Error>> {
        assert_one(
            &[package(
                "dsp",
                vec![workspace("wav_files", DependencyKind::Normal)],
            )],
            "real-time core crate depends on core crate `wav_files`",
        )?;
        // Dev-dependencies follow the tier order too.
        assert_one(
            &[package(
                "project_model",
                vec![workspace("project_storage", DependencyKind::Dev)],
            )],
            "depends on I/O crate `project_storage`",
        )
    }

    #[test]
    fn test_check_packages_reports_dependency_on_tooling() -> Result<(), Box<dyn Error>> {
        assert_one(
            &[package(
                BINARY_CRATE,
                vec![workspace("xtask", DependencyKind::Build)],
            )],
            "depends on tooling crate `xtask`",
        )
    }

    #[test]
    fn test_check_packages_reports_realtime_third_party() -> Result<(), Box<dyn Error>> {
        assert_one(
            &[package(
                "dsp",
                vec![registry("thiserror"), registry("rustfft")],
            )],
            "third-party `rustfft`",
        )
    }

    #[test]
    fn test_check_packages_reports_platform_crate_elsewhere() -> Result<(), Box<dyn Error>> {
        assert_one(
            &[package("import_export", vec![registry("cpal")])],
            "`cpal`",
        )?;
        assert_one(
            &[package(UI_CRATE, vec![registry("objc2-foundation")])],
            "`objc2-foundation`",
        )?;
        // Each platform crate has its own system's bindings only.
        assert_one(
            &[package(MAC, vec![registry("windows")])],
            "only `windows_platform` may",
        )?;
        assert_one(
            &[package(WINDOWS, vec![registry("objc2")])],
            "only `macos_platform` may",
        )?;
        assert_one(
            &[package(BINARY_CRATE, vec![registry("windows-sys")])],
            "`windows-sys`",
        )
    }

    #[test]
    fn test_check_packages_reports_platform_crate_on_the_other() -> Result<(), Box<dyn Error>> {
        for (from, to) in [(MAC, WINDOWS), (WINDOWS, MAC)] {
            assert_one(
                &[package(from, vec![workspace(to, DependencyKind::Normal)])],
                &format!("depends on `{to}`: only `debussy` may"),
            )?;
        }
        Ok(())
    }

    #[test]
    fn test_check_packages_reports_platform_crate_for_another_target() -> Result<(), Box<dyn Error>>
    {
        let binary = |dep| [package(BINARY_CRATE, vec![dep])];
        assert_one(&binary(on_platform(MAC, None)), "for every target")?;
        assert_one(
            &binary(on_platform(WINDOWS, Some("cfg(target_os = \"macos\")"))),
            "[target.'cfg(target_os = \"windows\")'.dependencies]",
        )
    }

    #[test]
    fn test_check_packages_reports_platform_crate_named_twice() -> Result<(), Box<dyn Error>> {
        let packages = [package(BINARY_CRATE, vec![])];
        let files: Vec<String> = ["src/main.rs", "src/platform.rs", "tests/codecs.rs"]
            .iter()
            .map(|f| format!("crates/debussy/{f}"))
            .collect();
        let read = |path: &str| {
            Ok(match path {
                "crates/debussy/src/main.rs" => {
                    format!("{FORBID_UNSAFE}\n// Not macos_platform.\nmod platform;\n")
                }
                _ => format!("{FORBID_UNSAFE}\npub use windows_platform::folders;\n"),
            })
        };
        let found = check_packages(&packages, VERSION, &files, &read)?;
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].path, "crates/debussy/tests/codecs.rs");
        assert!(found[0].message.contains("names `windows_platform`"));
        Ok(())
    }

    #[test]
    fn test_check_packages_reports_guard_outside_dev() -> Result<(), Box<dyn Error>> {
        assert_one(
            &[package(
                "dsp",
                vec![workspace(GUARD_CRATE, DependencyKind::Normal)],
            )],
            "only in [dev-dependencies]",
        )?;
        assert_one(
            &[package(
                "dsp",
                vec![workspace(GUARD_CRATE, DependencyKind::Build)],
            )],
            "only in [dev-dependencies]",
        )
    }

    #[test]
    fn test_check_packages_reports_unlisted_crate() -> Result<(), Box<dyn Error>> {
        assert_one(
            &[package("mystery", vec![])],
            "`mystery` is not in the crate table",
        )
    }

    #[test]
    fn test_check_packages_reports_platform_and_ui_rules() -> Result<(), Box<dyn Error>> {
        // Platform and UI share a tier, so only the two specific rules catch this edge.
        let found = messages(&[package(
            UI_CRATE,
            vec![workspace(MAC, DependencyKind::Normal)],
        )])?;
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found[0].contains("only `debussy` may"), "{found:?}");
        assert!(
            found[1].contains("`debussy_ui` depends on platform crate"),
            "{found:?}"
        );
        assert_one(
            &[package(
                UI_CRATE,
                vec![workspace("project_storage", DependencyKind::Normal)],
            )],
            "`debussy_ui` depends on I/O crate `project_storage`",
        )
    }

    #[test]
    fn test_check_packages_reports_version_drift() -> Result<(), Box<dyn Error>> {
        let mut drifted = package("wav_files", vec![]);
        drifted.version = "0.0.0".into();
        assert_one(
            &[drifted],
            "version 0.0.0 differs from the workspace version 0.1.0",
        )
    }

    #[test]
    fn test_check_packages_reports_missing_clippy_toml() -> Result<(), Box<dyn Error>> {
        let packages = [package("dsp", vec![]), package("wav_files", vec![])];
        let read = |_: &str| Ok(FORBID_UNSAFE.to_string());
        let found = check_packages(&packages, VERSION, &[], &read)?;
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].message.contains("crates/dsp/clippy.toml"));
        Ok(())
    }

    #[test]
    fn test_check_packages_reports_missing_forbid_unsafe() -> Result<(), Box<dyn Error>> {
        let packages = [
            package("wav_files", vec![]),
            package(GUARD_CRATE, vec![]),
            package(MAC, vec![]),
            package(WINDOWS, vec![]),
        ];
        let read = |_: &str| {
            Ok("#![deny(unsafe_code)]\n// #![forbid(unsafe_code)] in a comment\n".to_string())
        };
        let found = check_packages(&packages, VERSION, &[], &read)?;
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].path, "crates/wav_files/Cargo.toml");
        Ok(())
    }

    #[test]
    fn test_check_packages_scoped_unsafe_needs_deny_in_root() -> Result<(), Box<dyn Error>> {
        let packages = [package("audio_buffers", vec![])];
        let files = vec!["crates/audio_buffers/clippy.toml".to_string()];
        let neither = |_: &str| Ok("//! No attribute.\n".to_string());
        let found = check_packages(&packages, VERSION, &files, &neither)?;
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].message.contains(DENY_UNSAFE));
        for attribute in [DENY_UNSAFE, FORBID_UNSAFE] {
            let read = |_: &str| Ok(attribute.to_string());
            assert_eq!(check_packages(&packages, VERSION, &files, &read)?, vec![]);
        }
        Ok(())
    }

    #[test]
    fn test_check_packages_scoped_unsafe_only_in_its_module() -> Result<(), Box<dyn Error>> {
        for (name, allowed) in [
            ("audio_buffers", "src/queue.rs"),
            (MAC, "src/sys/mod.rs"),
            (WINDOWS, "src/sys.rs"),
            (WINDOWS, "src/sys/timers.rs"),
        ] {
            let packages = [package(name, vec![])];
            let files: Vec<String> = ["clippy.toml", "src/lib.rs", allowed, "src/system.rs"]
                .iter()
                .map(|f| format!("crates/{name}/{f}"))
                .collect();
            for source in [
                "#![allow(unsafe_code)]",
                "#[allow(unsafe_code, dead_code)]",
                "#[expect(unsafe_code)]",
                "    let x = unsafe { f() };",
            ] {
                let read = |path: &str| {
                    Ok(if path.ends_with("src/lib.rs") {
                        format!("//! The only `unsafe` code is elsewhere.\n{DENY_UNSAFE}\n")
                    } else {
                        format!("//! A module.\n{source}\n")
                    })
                };
                let found = check_packages(&packages, VERSION, &files, &read)?;
                assert_eq!(found.len(), 1, "{source}: {found:?}");
                assert_eq!(found[0].path, format!("crates/{name}/src/system.rs"));
            }
        }
        Ok(())
    }

    #[test]
    fn test_platforms_are_the_platform_crates() {
        let listed: Vec<&str> = CRATES
            .iter()
            .filter(|(_, kind)| *kind == Kind::Platform)
            .map(|(name, _)| *name)
            .collect();
        let described: Vec<&str> = PLATFORMS.iter().map(|p| p.name).collect();
        assert_eq!(listed, described);
    }

    #[test]
    fn test_crates_table_has_no_duplicates() {
        for (i, (name, _)) in CRATES.iter().enumerate() {
            assert!(
                !CRATES[i + 1..].iter().any(|(n, _)| n == name),
                "{name} listed twice"
            );
        }
    }
}
