use chrono::{DateTime, Local};
use clap::Parser;
use colored::*;
use rayon::prelude::*;
use std::collections::HashSet;
use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(name = "whence")]
#[command(about = "Locate commands in PATH", long_about = None)]
struct Cli {
    /// Show all matches in PATH instead of just the first
    #[arg(short, long)]
    all: bool,

    /// Show symlink targets with full resolved paths
    #[arg(short = 'L', long)]
    symlinks: bool,

    /// Remove duplicate paths from results
    #[arg(short, long)]
    unique: bool,

    /// Show detailed file information (permissions, size, modified time)
    #[arg(short, long)]
    long: bool,

    /// Command names to search for
    #[arg(required = true)]
    commands: Vec<String>,
}

fn main() {
    let cli = Cli::parse();

    let path_var = env::var("PATH").unwrap_or_default();
    let mut all_found = true;

    for command in &cli.commands {
        let mut matches = find_in_path(command, &path_var, cli.all);

        // Deduplicate if requested
        if cli.unique {
            matches = deduplicate_paths(matches);
        }

        if matches.is_empty() {
            all_found = false;
        } else {
            for path in matches {
                print_path(&path, cli.long, cli.symlinks);
            }
        }
    }

    if !all_found {
        std::process::exit(1);
    }
}

/// Search for a command in PATH using parallel directory scanning
///
/// Returns all matching executable paths if `find_all` is true,
/// otherwise returns only the first match (respecting PATH order).
///
/// Uses concurrent search across PATH directories for blazingly fast performance.
fn find_in_path(command: &str, path_var: &str, find_all: bool) -> Vec<PathBuf> {
    let dirs = parse_path(path_var);

    // Parallel search across all PATH directories
    let mut matches: Vec<(usize, PathBuf)> = dirs
        .par_iter()
        .enumerate()
        .filter_map(|(index, dir)| {
            let candidate = dir.join(command);
            if is_executable(&candidate) {
                Some((index, candidate))
            } else {
                None
            }
        })
        .collect();

    // Sort by PATH order (index) to respect priority
    matches.sort_by_key(|(index, _)| *index);

    // Extract just the paths
    let results: Vec<PathBuf> = matches.into_iter().map(|(_, path)| path).collect();

    // Return first match or all matches
    if find_all {
        results
    } else {
        results.into_iter().take(1).collect()
    }
}

/// Parse PATH variable into individual directory paths
///
/// Handles edge cases:
/// - Empty components represent current directory (".")
/// - Whitespace-only components are treated as empty
fn parse_path(path_var: &str) -> Vec<PathBuf> {
    path_var
        .split(':')
        .map(|s| {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                PathBuf::from(".")
            } else {
                PathBuf::from(trimmed)
            }
        })
        .collect()
}

/// Check if a path exists and is executable
///
/// Returns true if:
/// - The file exists
/// - It's a regular file (not a directory)
/// - The user has execute permission
fn is_executable(path: &Path) -> bool {
    if let Ok(metadata) = fs::metadata(path) {
        if !metadata.is_file() {
            return false;
        }

        let permissions = metadata.permissions();
        let mode = permissions.mode();

        // Check if any execute bit is set (user, group, or other)
        (mode & 0o111) != 0
    } else {
        false
    }
}

/// Remove duplicate paths while preserving order
///
/// Returns a new vector with only unique paths, maintaining the order
/// of first occurrence.
fn deduplicate_paths(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut result = Vec::new();

    for path in paths {
        if seen.insert(path.clone()) {
            result.push(path);
        }
    }

    result
}

/// Print a path with optional details and colorization
///
/// Supports:
/// - Long format with permissions, size, and modified time
/// - Symlink resolution with colorized arrows
/// - Colorized paths (green for executables, cyan for symlinks)
fn print_path(path: &Path, show_details: bool, show_symlinks: bool) {
    let symlink_metadata = fs::symlink_metadata(path).ok();
    let is_symlink = symlink_metadata.as_ref().map_or(false, |m| m.is_symlink());

    // Get symlink target if applicable
    let symlink_target = if is_symlink && show_symlinks {
        fs::read_link(path).ok().and_then(|target| {
            let absolute_target = if target.is_absolute() {
                target
            } else {
                if let Some(parent) = path.parent() {
                    parent.join(&target)
                        .canonicalize()
                        .unwrap_or(parent.join(target))
                } else {
                    target
                }
            };
            Some(absolute_target)
        })
    } else {
        None
    };

    if show_details {
        // Get metadata (following symlinks for file info)
        if let Ok(metadata) = fs::metadata(path) {
            let perms = format_permissions(metadata.permissions().mode());
            let size = format_size(metadata.len());
            let modified = format_modified_time(&metadata);

            print!("{} {:>8} {:>12} ",
                perms.bright_yellow(),
                size.bright_cyan(),
                modified.bright_blue()
            );
        }
    }

    // Print the path with color
    let path_str = path.display().to_string();
    let colored_path = if is_symlink {
        path_str.bright_cyan()
    } else {
        path_str.bright_green()
    };

    println!("{}", colored_path);

    // Print symlink target on second line if applicable
    if let Some(target) = symlink_target {
        println!("  └→ {}", target.display().to_string().bright_magenta());
    }
}

/// Format Unix permissions in rwxrwxrwx format
fn format_permissions(mode: u32) -> String {
    let user = triplet(mode, 6);
    let group = triplet(mode, 3);
    let other = triplet(mode, 0);
    format!("{}{}{}", user, group, other)
}

/// Format a permission triplet (rwx)
fn triplet(mode: u32, shift: u32) -> String {
    let read = if mode & (0o4 << shift) != 0 { 'r' } else { '-' };
    let write = if mode & (0o2 << shift) != 0 { 'w' } else { '-' };
    let exec = if mode & (0o1 << shift) != 0 { 'x' } else { '-' };
    format!("{}{}{}", read, write, exec)
}

/// Format file size in human-readable format
fn format_size(size: u64) -> String {
    const UNITS: &[&str] = &["B", "K", "M", "G", "T"];
    let mut size = size as f64;
    let mut unit_idx = 0;

    while size >= 1024.0 && unit_idx < UNITS.len() - 1 {
        size /= 1024.0;
        unit_idx += 1;
    }

    if unit_idx == 0 {
        format!("{}{}", size as u64, UNITS[unit_idx])
    } else {
        format!("{:.1}{}", size, UNITS[unit_idx])
    }
}

/// Format modified time in human-readable format
fn format_modified_time(metadata: &fs::Metadata) -> String {
    if let Ok(modified) = metadata.modified() {
        let datetime: DateTime<Local> = modified.into();
        datetime.format("%b %d %H:%M").to_string()
    } else {
        "unknown".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_path_basic() {
        let path = "/usr/bin:/usr/local/bin:/bin";
        let dirs = parse_path(path);
        assert_eq!(dirs.len(), 3);
        assert_eq!(dirs[0], PathBuf::from("/usr/bin"));
        assert_eq!(dirs[1], PathBuf::from("/usr/local/bin"));
        assert_eq!(dirs[2], PathBuf::from("/bin"));
    }

    #[test]
    fn test_parse_path_empty_component() {
        let path = "/usr/bin::/bin";
        let dirs = parse_path(path);
        assert_eq!(dirs.len(), 3);
        assert_eq!(dirs[0], PathBuf::from("/usr/bin"));
        assert_eq!(dirs[1], PathBuf::from("."));
        assert_eq!(dirs[2], PathBuf::from("/bin"));
    }

    #[test]
    fn test_parse_path_leading_colon() {
        let path = ":/usr/bin";
        let dirs = parse_path(path);
        assert_eq!(dirs.len(), 2);
        assert_eq!(dirs[0], PathBuf::from("."));
        assert_eq!(dirs[1], PathBuf::from("/usr/bin"));
    }

    #[test]
    fn test_parse_path_trailing_colon() {
        let path = "/usr/bin:";
        let dirs = parse_path(path);
        assert_eq!(dirs.len(), 2);
        assert_eq!(dirs[0], PathBuf::from("/usr/bin"));
        assert_eq!(dirs[1], PathBuf::from("."));
    }

    #[test]
    fn test_parse_path_empty() {
        let path = "";
        let dirs = parse_path(path);
        assert_eq!(dirs.len(), 1);
        assert_eq!(dirs[0], PathBuf::from("."));
    }

    #[test]
    fn test_find_in_path_finds_common_commands() {
        let path_var = env::var("PATH").unwrap_or_default();

        // Test with a command that should exist on most systems
        let results = find_in_path("sh", &path_var, false);
        assert!(!results.is_empty(), "sh should be found in PATH");
        assert!(results[0].ends_with("sh"));
    }

    #[test]
    fn test_find_in_path_nonexistent() {
        let path_var = "/usr/bin:/bin";
        let results = find_in_path("nonexistent_command_xyz", &path_var, false);
        assert!(results.is_empty());
    }

    #[test]
    fn test_find_in_path_all_flag() {
        let path_var = env::var("PATH").unwrap_or_default();

        // Find all instances of a common command
        let results_all = find_in_path("sh", &path_var, true);
        let results_first = find_in_path("sh", &path_var, false);

        assert!(!results_first.is_empty());
        assert_eq!(results_first.len(), 1);
        assert!(results_all.len() >= results_first.len());
    }
}
