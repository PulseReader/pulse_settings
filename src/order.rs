pub(crate) type Ranks<K> = Vec<(K, f64)>;

pub(crate) fn rank_of<K: PartialEq>(ranks: &[(K, f64)], key: &K) -> Option<f64> {
    ranks.iter().find(|held| held.0 == *key).map(|held| held.1)
}

pub(crate) fn arrange<K: PartialEq + Clone>(
    order: impl IntoIterator<Item = K>,
    held: &[(K, f64)],
) -> Ranks<K> {
    let order: Vec<K> = order.into_iter().collect();
    let old: Vec<Option<f64>> = order.iter().map(|key| rank_of(held, key)).collect();
    let mut ranks = Ranks::with_capacity(order.len());
    let mut last: Option<f64> = None;
    for (at, key) in order.into_iter().enumerate() {
        let after_last = |rank: f64| last.is_none_or(|last| rank > last);
        let next = old[at + 1..]
            .iter()
            .flatten()
            .copied()
            .find(|rank| after_last(*rank));
        let rank = match old[at] {
            Some(rank) if after_last(rank) && next.is_none_or(|next| rank < next) => rank,
            _ => match (last, next) {
                (Some(last), Some(next)) => (last + next) / 2.0,
                (Some(last), None) => last + 1.0,
                (None, Some(next)) => next - 1.0,
                (None, None) => 0.0,
            },
        };
        ranks.push((key, rank));
        last = Some(rank);
    }
    ranks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moved(held: &[(char, f64)], order: &str) -> (String, usize) {
        let ranks = arrange(order.chars(), held);
        let mut sorted = ranks.clone();
        sorted.sort_by(|a, b| a.1.total_cmp(&b.1));
        let changed = ranks
            .iter()
            .filter(|(key, rank)| rank_of(held, key) != Some(*rank))
            .count();
        (sorted.iter().map(|held| held.0).collect(), changed)
    }

    #[test]
    fn only_what_moved_gets_a_new_rank() {
        let held = [('a', 0.0), ('b', 1.0), ('c', 2.0)];
        assert_eq!(moved(&held, "abc"), ("abc".into(), 0));
        assert_eq!(moved(&held, "xabc"), ("xabc".into(), 1));
        assert_eq!(moved(&held, "abcx"), ("abcx".into(), 1));
        assert_eq!(moved(&held, "axbc"), ("axbc".into(), 1));
        assert_eq!(moved(&held, "cab"), ("cab".into(), 1));
        assert_eq!(moved(&held, "ac"), ("ac".into(), 0));
        assert_eq!(moved(&[], "abc"), ("abc".into(), 3));
    }
}
