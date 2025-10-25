use chrono::{DateTime, Local};
use clap::Parser;
use colored::Colorize;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Parser)]
#[command(name = "whence")]
#[command(about = "Locate commands in PATH", long_about = None)]
#[allow(clippy::struct_excessive_bools)]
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

    /// Show performance statistics
    #[arg(short, long)]
    stats: bool,

    /// Output results as JSON
    #[arg(short, long)]
    json: bool,

    /// Command names to search for
    #[arg(required = true)]
    commands: Vec<String>,
}

#[derive(Debug, Default)]
struct SearchStats {
    directories_searched: usize,
    files_checked: usize,
    matches_found: usize,
    duration_micros: u128,
}

#[derive(Debug, Serialize, Deserialize)]
struct JsonMatch {
    command: String,
    path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    symlink_target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    size: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    permissions: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    modified: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct JsonOutput {
    matches: Vec<JsonMatch>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stats: Option<JsonStats>,
}

#[derive(Debug, Serialize, Deserialize)]
struct JsonStats {
    directories_searched: usize,
    files_checked: usize,
    matches_found: usize,
    duration_micros: u128,
}

fn main() {
    let cli = Cli::parse();

    let start_time = Instant::now();
    let path_var = env::var("PATH").unwrap_or_default();
    let path_dirs = parse_path(&path_var);

    let mut stats = SearchStats {
        directories_searched: path_dirs.len(),
        files_checked: 0,
        matches_found: 0,
        duration_micros: 0,
    };

    let mut all_found = true;
    let mut json_matches = Vec::new();

    for command in &cli.commands {
        let (mut matches, files_checked) = find_in_path_with_stats(command, &path_var, cli.all);
        stats.files_checked += files_checked;

        // Deduplicate if requested
        if cli.unique {
            matches = deduplicate_paths(matches);
        }

        if matches.is_empty() {
            all_found = false;
        } else {
            stats.matches_found += matches.len();

            if cli.json {
                // Collect JSON data
                for path in matches {
                    json_matches.push(build_json_match(command, &path, cli.symlinks, cli.long));
                }
            } else {
                // Print regular output
                for path in matches {
                    print_path(&path, cli.long, cli.symlinks);
                }
            }
        }
    }

    stats.duration_micros = start_time.elapsed().as_micros();

    // Output JSON if requested
    if cli.json {
        let output = JsonOutput {
            matches: json_matches,
            stats: if cli.stats {
                Some(JsonStats {
                    directories_searched: stats.directories_searched,
                    files_checked: stats.files_checked,
                    matches_found: stats.matches_found,
                    duration_micros: stats.duration_micros,
                })
            } else {
                None
            },
        };
        println!("{}", serde_json::to_string_pretty(&output).unwrap());
    } else if cli.stats {
        // Print stats in human-readable format
        print_stats(&stats);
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
/// Also returns the number of files checked for statistics.
/// Uses concurrent search across PATH directories for blazingly fast performance.
fn find_in_path_with_stats(command: &str, path_var: &str, find_all: bool) -> (Vec<PathBuf>, usize) {
    let dirs = parse_path(path_var);
    let files_checked = dirs.len(); // We check one file per directory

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
    let final_results = if find_all {
        results
    } else {
        results.into_iter().take(1).collect()
    };

    (final_results, files_checked)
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
    let is_symlink = symlink_metadata
        .as_ref()
        .is_some_and(std::fs::Metadata::is_symlink);

    // Get symlink target if applicable
    let symlink_target = if is_symlink && show_symlinks {
        fs::read_link(path).ok().map(|target| {
            if target.is_absolute() {
                target
            } else if let Some(parent) = path.parent() {
                parent
                    .join(&target)
                    .canonicalize()
                    .unwrap_or(parent.join(target))
            } else {
                target
            }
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

            print!(
                "{} {:>8} {:>12} ",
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

    println!("{colored_path}");

    // Print symlink target on second line if applicable
    if let Some(target) = symlink_target {
        println!("  └→ {}", target.display().to_string().bright_magenta());
    }
}

/// Build a JSON match object for a found executable
fn build_json_match(
    command: &str,
    path: &Path,
    show_symlinks: bool,
    show_details: bool,
) -> JsonMatch {
    let symlink_metadata = fs::symlink_metadata(path).ok();
    let is_symlink = symlink_metadata
        .as_ref()
        .is_some_and(std::fs::Metadata::is_symlink);

    let symlink_target = if is_symlink && show_symlinks {
        fs::read_link(path).ok().map(|target| {
            let absolute_target = if target.is_absolute() {
                target
            } else if let Some(parent) = path.parent() {
                parent
                    .join(&target)
                    .canonicalize()
                    .unwrap_or(parent.join(target))
            } else {
                target
            };
            absolute_target.display().to_string()
        })
    } else {
        None
    };

    let (size, permissions, modified) = if show_details {
        fs::metadata(path)
            .ok()
            .map_or((None, None, None), |metadata| {
                (
                    Some(metadata.len()),
                    Some(format_permissions(metadata.permissions().mode())),
                    Some(format_modified_time(&metadata)),
                )
            })
    } else {
        (None, None, None)
    };

    JsonMatch {
        command: command.to_string(),
        path: path.display().to_string(),
        symlink_target,
        size,
        permissions,
        modified,
    }
}

/// Print performance statistics in human-readable format
fn print_stats(stats: &SearchStats) {
    eprintln!();
    eprintln!("{}", "Statistics:".bright_white().bold());
    eprintln!(
        "  {} {}",
        "Directories searched:".bright_cyan(),
        stats.directories_searched
    );
    eprintln!(
        "  {} {}",
        "Files checked:".bright_cyan(),
        stats.files_checked
    );
    eprintln!(
        "  {} {}",
        "Matches found:".bright_cyan(),
        stats.matches_found
    );
    let duration_ms = f64::from(u32::try_from(stats.duration_micros).unwrap_or(u32::MAX)) / 1000.0;
    eprintln!("  {} {:.2} ms", "Time taken:".bright_cyan(), duration_ms);
}

/// Format Unix permissions in rwxrwxrwx format
fn format_permissions(mode: u32) -> String {
    let user = triplet(mode, 6);
    let group = triplet(mode, 3);
    let other = triplet(mode, 0);
    format!("{user}{group}{other}")
}

/// Format a permission triplet (rwx)
fn triplet(mode: u32, shift: u32) -> String {
    let read = if mode & (0o4 << shift) != 0 { 'r' } else { '-' };
    let write = if mode & (0o2 << shift) != 0 { 'w' } else { '-' };
    let exec = if mode & (0o1 << shift) != 0 { 'x' } else { '-' };
    format!("{read}{write}{exec}")
}

/// Format file size in human-readable format
fn format_size(size: u64) -> String {
    const UNITS: &[&str] = &["B", "K", "M", "G", "T"];
    let original_size = size;
    let mut size_f64 = f64::from(u32::try_from(size).unwrap_or(u32::MAX));
    let mut unit_idx = 0;

    while size_f64 >= 1024.0 && unit_idx < UNITS.len() - 1 {
        size_f64 /= 1024.0;
        unit_idx += 1;
    }

    if unit_idx == 0 {
        format!("{}{}", original_size, UNITS[unit_idx])
    } else {
        format!("{:.1}{}", size_f64, UNITS[unit_idx])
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

    // Helper function for tests
    fn find_in_path(command: &str, path_var: &str, find_all: bool) -> Vec<PathBuf> {
        let (results, _) = find_in_path_with_stats(command, path_var, find_all);
        results
    }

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
        let results = find_in_path("nonexistent_command_xyz", path_var, false);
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
