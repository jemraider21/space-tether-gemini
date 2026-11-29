use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

use crate::paths;

/// Summary of symlinks created or verified during `tether skills sync`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillSyncReport {
    pub source_dir: PathBuf,
    pub skills_found: Vec<String>,
    pub linked_targets: Vec<PathBuf>,
}

/// Returns the default target harness skill directories for Claude Code, Codex, and OpenCode.
pub fn default_harness_skill_dirs() -> Result<Vec<PathBuf>> {
    let home = paths::home_dir()?;
    let config_dir = dirs::config_dir().unwrap_or_else(|| home.join(".config"));
    Ok(vec![
        home.join(".claude").join("skills"),
        home.join(".codex").join("skills"),
        config_dir.join("opencode").join("skills"),
    ])
}

/// Resolves the shared Space Tether skills source directory:
/// checks explicit override -> `$SYNC_REPO/skills` -> `~/.local/share/space-tether/skills` -> `./skills`.
pub fn resolve_skills_source_dir(explicit: Option<&Path>, sync_repo: &Path) -> Option<PathBuf> {
    if let Some(p) = explicit
        && p.is_dir()
    {
        return Some(p.to_path_buf());
    }
    let sync_skills = sync_repo.join("skills");
    if sync_skills.is_dir() {
        return Some(sync_skills);
    }
    if let Some(data_dir) = dirs::data_local_dir() {
        let installed = data_dir.join("space-tether").join("skills");
        if installed.is_dir() {
            return Some(installed);
        }
    }
    let cwd_skills = PathBuf::from("skills");
    if cwd_skills.is_dir() {
        return Some(cwd_skills);
    }
    None
}

/// Symlinks every skill folder (subdirectories containing `SKILL.md`) from `source_dir`
/// into each harness directory in `target_dirs`.
pub fn sync_skills_to_targets(
    source_dir: &Path,
    target_dirs: &[PathBuf],
) -> Result<SkillSyncReport> {
    let canonical_source = fs::canonicalize(source_dir).with_context(|| {
        format!(
            "skills source directory does not exist: {}",
            source_dir.display()
        )
    })?;

    let mut skill_dirs = Vec::new();
    for entry in fs::read_dir(&canonical_source)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() && path.join("SKILL.md").is_file() {
            skill_dirs.push(path);
        }
    }
    skill_dirs.sort();

    let mut skills_found = Vec::new();
    let mut linked_targets = Vec::new();

    for skill_path in &skill_dirs {
        let Some(name) = skill_path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        skills_found.push(name.to_string());

        for target_root in target_dirs {
            fs::create_dir_all(target_root).with_context(|| {
                format!(
                    "failed to create harness skill dir {}",
                    target_root.display()
                )
            })?;
            let link_path = target_root.join(name);
            ensure_symlink(skill_path, &link_path)?;
            linked_targets.push(link_path);
        }
    }

    Ok(SkillSyncReport {
        source_dir: canonical_source,
        skills_found,
        linked_targets,
    })
}

fn ensure_symlink(target: &Path, link_path: &Path) -> Result<()> {
    if let Ok(meta) = fs::symlink_metadata(link_path) {
        if meta.file_type().is_symlink() {
            if let Ok(existing) = fs::read_link(link_path)
                && existing == target
            {
                return Ok(());
            }
            fs::remove_file(link_path)?;
        } else {
            // Do not clobber a non-symlink user-managed directory.
            return Ok(());
        }
    }

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link_path).with_context(|| {
            format!(
                "failed to symlink {} -> {}",
                link_path.display(),
                target.display()
            )
        })?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn symlinks_skills_into_all_harnesses_idempotently() {
        let tmp = TempDir::new().unwrap();
        let src = tmp.path().join("skills");
        fs::create_dir_all(src.join("diagnose-crash")).unwrap();
        fs::write(src.join("diagnose-crash/SKILL.md"), "# Diagnose\n").unwrap();

        let targets = vec![
            tmp.path().join("claude/skills"),
            tmp.path().join("codex/skills"),
            tmp.path().join("opencode/skills"),
        ];

        let first = sync_skills_to_targets(&src, &targets).expect("first sync");
        assert_eq!(first.skills_found, vec!["diagnose-crash"]);
        assert_eq!(first.linked_targets.len(), 3);

        // Running again should succeed idempotently
        let second = sync_skills_to_targets(&src, &targets).expect("second sync");
        assert_eq!(second.linked_targets.len(), 3);
        assert!(targets[0].join("diagnose-crash/SKILL.md").exists());
    }
}
