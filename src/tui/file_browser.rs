use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserTarget {
    DiskPath,
}

#[derive(Debug, Clone)]
pub struct FileBrowserEntry {
    pub path: PathBuf,
    pub name: String,
    pub is_dir: bool,
    pub is_parent: bool,
}

pub struct FileBrowser {
    pub current_dir: PathBuf,
    pub entries: Vec<FileBrowserEntry>,
    pub selected_index: usize,
    pub scroll_offset: usize,
    pub filter: String,
    pub default_name: String,
    pub target: BrowserTarget,
}

impl FileBrowser {
    pub fn new<P: AsRef<Path>>(start_dir: P, default_name: &str, target: BrowserTarget) -> Self {
        let mut dir = start_dir.as_ref().to_path_buf();
        if !dir.exists() || !dir.is_dir() {
            if let Some(parent) = dir.parent() {
                if parent.exists() && parent.is_dir() {
                    dir = parent.to_path_buf();
                } else if let Ok(cwd) = std::env::current_dir() {
                    dir = cwd;
                }
            } else if let Ok(cwd) = std::env::current_dir() {
                dir = cwd;
            }
        }

        let mut browser = Self {
            current_dir: dir,
            entries: Vec::new(),
            selected_index: 0,
            scroll_offset: 0,
            filter: String::new(),
            default_name: default_name.to_string(),
            target,
        };
        browser.refresh_entries();
        browser
    }

    pub fn refresh_entries(&mut self) {
        let mut entries = Vec::new();

        // Add parent directory entry ".."
        if self.current_dir.parent().is_some() {
            entries.push(FileBrowserEntry {
                path: self.current_dir.join(".."),
                name: ".. (Parent Directory)".to_string(),
                is_dir: true,
                is_parent: true,
            });
        }

        // Scan directory files and subdirectories
        if let Ok(dir_entries) = fs::read_dir(&self.current_dir) {
            let mut dirs = Vec::new();
            let mut files = Vec::new();

            for entry in dir_entries.flatten() {
                let path = entry.path();
                let file_name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();

                // Skip hidden files/directories unless explicitly named
                if file_name.starts_with('.') {
                    continue;
                }

                let is_dir = entry.file_type().map(|ft| ft.is_dir()).unwrap_or(false);
                let browser_entry = FileBrowserEntry {
                    path,
                    name: file_name,
                    is_dir,
                    is_parent: false,
                };

                if is_dir {
                    dirs.push(browser_entry);
                } else {
                    files.push(browser_entry);
                }
            }

            dirs.sort_by_key(|a| a.name.to_lowercase());
            files.sort_by_key(|a| a.name.to_lowercase());

            entries.extend(dirs);
            entries.extend(files);
        }

        self.entries = entries;
        self.selected_index = 0;
        self.scroll_offset = 0;
    }

    pub fn filtered_indices(&self) -> Vec<usize> {
        if self.filter.is_empty() {
            return (0..self.entries.len()).collect();
        }

        let f = self.filter.to_lowercase();
        let mut matches = Vec::new();

        for (i, entry) in self.entries.iter().enumerate() {
            if entry.is_parent {
                if f == "." || f == ".." {
                    matches.push(i);
                }
                continue;
            }
            let name_lower = entry.name.to_lowercase();
            if name_lower.starts_with(&f) || name_lower.contains(&f) {
                matches.push(i);
            }
        }
        matches
    }

    pub fn select_next(&mut self) {
        let count = self.filtered_indices().len();
        if count > 0 {
            self.selected_index = (self.selected_index + 1) % count;
        }
    }

    pub fn select_prev(&mut self) {
        let count = self.filtered_indices().len();
        if count > 0 {
            if self.selected_index == 0 {
                self.selected_index = count - 1;
            } else {
                self.selected_index -= 1;
            }
        }
    }

    pub fn adjust_scroll(&mut self, visible_height: usize) {
        if visible_height == 0 {
            return;
        }
        if self.selected_index < self.scroll_offset {
            self.scroll_offset = self.selected_index;
        } else if self.selected_index >= self.scroll_offset + visible_height {
            self.scroll_offset = self.selected_index - visible_height + 1;
        }
    }

    pub fn add_filter_char(&mut self, c: char) {
        self.filter.push(c);
        self.selected_index = 0;
        self.scroll_offset = 0;
    }

    pub fn pop_filter_char(&mut self) {
        if !self.filter.is_empty() {
            self.filter.pop();
            self.selected_index = 0;
            self.scroll_offset = 0;
        } else {
            self.go_up();
        }
    }

    pub fn clear_filter(&mut self) {
        self.filter.clear();
        self.selected_index = 0;
        self.scroll_offset = 0;
    }

    pub fn go_up(&mut self) {
        if let Some(parent) = self.current_dir.parent().map(|p| p.to_path_buf()) {
            self.current_dir = parent;
            self.filter.clear();
            self.refresh_entries();
        }
    }

    pub fn enter_selected(&mut self) -> Option<PathBuf> {
        let indices = self.filtered_indices();
        if let Some(&entry_idx) = indices.get(self.selected_index) {
            let entry = &self.entries[entry_idx];
            if entry.is_parent {
                self.go_up();
                None
            } else if entry.is_dir {
                self.current_dir = entry.path.clone();
                self.filter.clear();
                self.refresh_entries();
                None
            } else {
                Some(entry.path.clone())
            }
        } else {
            None
        }
    }

    pub fn create_disk_in_current_dir(&self) -> PathBuf {
        let filename = format!("{}.qcow2", self.default_name);
        self.current_dir.join(filename)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_file_browser_navigation() {
        let temp_dir = std::env::temp_dir();
        let mut browser = FileBrowser::new(&temp_dir, "test-vm", BrowserTarget::DiskPath);
        assert_eq!(browser.target, BrowserTarget::DiskPath);

        let initial_len = browser.filtered_indices().len();
        if initial_len > 1 {
            browser.select_next();
            assert_eq!(browser.selected_index, 1);
            browser.select_prev();
            assert_eq!(browser.selected_index, 0);
        }
    }

    #[test]
    fn test_file_browser_filtering() {
        let temp_dir = std::env::temp_dir();
        let mut browser = FileBrowser::new(&temp_dir, "test-vm", BrowserTarget::DiskPath);
        browser.add_filter_char('n');
        assert_eq!(browser.filter, "n");
        browser.clear_filter();
        assert!(browser.filter.is_empty());
    }

    #[test]
    fn test_file_browser_filter_skips_parent_dir() {
        let temp_dir = std::env::temp_dir();
        let mut browser = FileBrowser::new(&temp_dir, "test-vm", BrowserTarget::DiskPath);
        browser.entries = vec![
            FileBrowserEntry {
                path: PathBuf::from("/"),
                name: ".. (Parent Directory)".to_string(),
                is_dir: true,
                is_parent: true,
            },
            FileBrowserEntry {
                path: PathBuf::from("/test-image.qcow2"),
                name: "test-image.qcow2".to_string(),
                is_dir: false,
                is_parent: false,
            },
        ];

        // Without filter, both .. and test-image are present
        assert_eq!(browser.filtered_indices().len(), 2);

        // When typing 'test', '..' is skipped and test-image is at index 0
        browser.add_filter_char('t');
        let filtered = browser.filtered_indices();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0], 1); // points to test-image.qcow2
    }
}
