//! What the person loves. Android has favorites of its own, and asks each time an app changes one.
//! So those count, and what's chosen in Waylary is kept beside them, in a file of its own.

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
};

#[derive(Default)]
pub struct Favorites {
    /// Android's.
    given: HashSet<i64>,
    /// What was said here, which goes over that.
    said: HashMap<i64, bool>,
    file: Option<PathBuf>,
}

impl Favorites {
    pub fn read(file: Option<PathBuf>) -> Self {
        let text = file.as_ref().and_then(|file| std::fs::read_to_string(file).ok()).unwrap_or_default();
        let said = text.lines().filter_map(|line| Some((line.get(1..)?.parse().ok()?, line.starts_with('+')))).collect();
        Self { given: HashSet::new(), said, file }
    }

    pub fn give(&mut self, given: HashSet<i64>) {
        self.given = given;
    }

    pub fn has(&self, id: i64) -> bool {
        self.said.get(&id).copied().unwrap_or_else(|| self.given.contains(&id))
    }

    /// Loves all of them, or none of them any more if all are already. Gives which it was.
    pub fn turn(&mut self, ids: &[i64]) -> bool {
        let loves = !ids.iter().all(|id| self.has(*id));
        for id in ids {
            if self.given.contains(id) == loves {
                self.said.remove(id);
            } else {
                self.said.insert(*id, loves);
            }
        }
        self.keep();
        loves
    }

    fn keep(&self) {
        let Some(file) = &self.file else { return };
        let mut lines: Vec<_> = self.said.iter().map(|(id, loves)| format!("{}{id}\n", if *loves { '+' } else { '-' })).collect();
        lines.sort_unstable();
        // Whole or not at all: they're nowhere else.
        let part = file.with_extension("part");
        if let Err(error) = std::fs::write(&part, lines.concat()).and_then(|()| std::fs::rename(&part, file)) {
            log::error!("favorites can't be kept: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_are_kept_and_go_over_androids() {
        let file = std::env::temp_dir().join(format!("waylary-favorites-{}", std::process::id()));
        let mut favorites = Favorites::read(Some(file.clone()));
        favorites.give(HashSet::from([1, 2]));
        assert!(favorites.has(1) && !favorites.has(3));
        assert!(favorites.turn(&[1, 3]), "one of them wasn't yet");
        assert!(!favorites.turn(&[2]));
        let mut again = Favorites::read(Some(file.clone()));
        again.give(HashSet::from([1, 2]));
        assert!(again.has(1) && !again.has(2) && again.has(3) && !again.has(4));
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn what_makes_no_sense_is_left_out() {
        let file = std::env::temp_dir().join(format!("waylary-broken-{}", std::process::id()));
        std::fs::write(&file, "+5\n\n+x\né\n-7").unwrap();
        let favorites = Favorites::read(Some(file.clone()));
        assert!(favorites.has(5) && !favorites.has(7) && favorites.said.len() == 2);
        std::fs::remove_file(file).unwrap();
    }
}
