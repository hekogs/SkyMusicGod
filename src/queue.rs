use std::collections::{BTreeMap, BTreeSet};

pub type Playlists = BTreeMap<String, Vec<String>>;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Repeat { #[default] Off, All, One }
impl Repeat {
    pub fn code(self) -> &'static str { match self { Self::Off => "off", Self::All => "all", Self::One => "one" } }
    pub fn from_code(s: &str) -> Self { match s { "all" => Self::All, "one" => Self::One, _ => Self::Off } }
    pub fn cycle(self) -> Self { match self { Self::Off => Self::All, Self::All => Self::One, Self::One => Self::Off } }
    pub fn label(self) -> &'static str { match self { Self::Off => "repeat_off", Self::All => "repeat_all", Self::One => "repeat_one" } }
}
pub fn safe_key(s: &str) -> bool {
    !s.is_empty() && s.len() <= 255 && !s.contains(['/', '\\']) && !s.chars().any(char::is_control)
}
/// Append imported tracks once, preserving existing order and respecting storage limits.
pub fn append_tracks(playlists: &mut Playlists, name: &str, keys: impl IntoIterator<Item=String>) -> bool {
    let mut total: usize = playlists.values().map(Vec::len).sum();
    let Some(list) = playlists.get_mut(name) else { return false };
    let mut seen: BTreeSet<String> = list.iter().cloned().collect();
    let mut changed = false;
    for key in keys {
        if list.len() >= 5000 || total >= 20000 { break; }
        if safe_key(&key) && seen.insert(key.clone()) {
            list.push(key);
            total += 1;
            changed = true;
        }
    }
    changed
}
pub fn ordered_indices(keys: &[String], playlist: Option<&Vec<String>>, favorites: Option<&BTreeSet<String>>) -> Vec<usize> {
    if let Some(list) = playlist {
        let lookup: BTreeMap<&str, usize> = keys.iter().enumerate().map(|(i,k)|(k.as_str(),i)).collect();
        list.iter().filter_map(|k| lookup.get(k.as_str()).copied()).collect()
    } else {
        keys.iter().enumerate().filter(|(_,k)| favorites.is_none_or(|f| f.contains(*k))).map(|(i,_)|i).collect()
    }
}
pub fn candidates(queue: &[usize], current: Option<usize>, backwards: bool, wrap: bool) -> Vec<usize> {
    let Some(at) = queue.iter().position(|i| Some(*i) == current) else {
        return if backwards { queue.iter().rev().copied().collect() } else { queue.to_vec() };
    };
    if backwards {
        let mut result: Vec<_> = queue[..at].iter().rev().copied().collect();
        if wrap { result.extend(queue[at+1..].iter().rev().copied()); result.push(queue[at]); }
        result
    } else {
        let mut result = queue[at+1..].to_vec();
        if wrap { result.extend_from_slice(&queue[..at]); result.push(queue[at]); }
        result
    }
}
/// Shuffle bag: no repeats until every available track has been attempted.
#[derive(Default)]
pub struct Shuffle {
    remaining: Vec<usize>,
    universe: Vec<usize>,
    history: Vec<usize>,
    seed: u64,
}
impl Shuffle {
    pub fn reset(&mut self) { self.remaining.clear(); self.universe.clear(); self.history.clear(); }
    pub fn choose(&mut self, queue: &[usize], current: Option<usize>, wrap: bool) -> Option<usize> {
        if self.universe != queue {
            self.reset(); self.universe = queue.to_vec(); self.remaining = queue.to_vec();
        }
        self.remaining.retain(|i| Some(*i) != current);
        if self.remaining.is_empty() && wrap {
            self.remaining = queue.iter().copied().filter(|i| Some(*i) != current).collect();
            if self.remaining.is_empty() { return queue.first().copied(); }
        }
        if self.remaining.is_empty() { return None; }
        if self.seed == 0 { self.seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos() as u64 | 1; }
        self.seed ^= self.seed << 13; self.seed ^= self.seed >> 7; self.seed ^= self.seed << 17;
        let next = self.remaining.swap_remove((self.seed as usize) % self.remaining.len());
        if let Some(i) = current { self.history.push(i); }
        Some(next)
    }
    pub fn previous(&mut self) -> Option<usize> { self.history.pop() }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn queue_order_and_wrap() {
        let keys = vec!["a".into(),"b".into(),"c".into()];
        let list = vec!["c".into(),"a".into(),"missing".into()];
        let q = ordered_indices(&keys,Some(&list),None);
        assert_eq!(q,vec![2,0]);
        assert!(candidates(&q,Some(0),false,false).is_empty());
        assert_eq!(candidates(&q,Some(0),false,true),vec![2,0]);
        assert_eq!(candidates(&q,Some(0),true,false),vec![2]);
    }
    #[test] fn append_tracks_preserves_membership_and_order() {
        let mut lists = Playlists::from([("Concert".into(),vec!["b".into(),"a".into()])]);
        assert!(append_tracks(&mut lists,"Concert",["a","c","c","d"].into_iter().map(String::from)));
        assert_eq!(lists["Concert"],vec!["b","a","c","d"]);
        assert!(!append_tracks(&mut lists,"Concert",["a","b"].into_iter().map(String::from)));
    }
    #[test] fn shuffle_exhausts_without_repeats() {
        let mut s = Shuffle::default(); let q = [0,1,2,3]; let mut current = Some(0); let mut seen = BTreeSet::from([0]);
        for _ in 0..3 { current=s.choose(&q,current,false); assert!(seen.insert(current.unwrap())); }
        assert_eq!(s.choose(&q,current,false),None);
        assert_ne!(s.choose(&q,current,true),current);
    }
}
