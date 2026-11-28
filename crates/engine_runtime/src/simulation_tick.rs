//! Stateless, versioned counter samples for game-owned simulation decisions.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SimulationTick {
    seed: u64,
    number: u64,
}
impl SimulationTick {
    pub const ALGORITHM_VERSION: u32 = 1;
    pub const fn new(seed: u64, number: u64) -> Self {
        Self { seed, number }
    }
    pub const fn seed(self) -> u64 {
        self.seed
    }
    pub const fn number(self) -> u64 {
        self.number
    }
    /// Repeating a stream at the same tick returns the same gameplay sample.
    /// Distinct decisions should use stable game-owned stream IDs.
    pub fn sample(self, stream: u64) -> u64 {
        fn mix(x: u64) -> u64 {
            let mut z = x.wrapping_add(0x9e3779b97f4a7c15);
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
            z ^ (z >> 31)
        }
        mix(mix(self.seed)
            ^ mix(self.number ^ 0xa0761d6478bd642f)
            ^ mix(stream ^ 0xe7037ed1a0b428db))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keyed_samples_do_not_depend_on_call_order() {
        let t = SimulationTick::new(42, 7);
        let a = t.sample(1);
        let b = t.sample(2);
        assert_eq!(a, t.sample(1));
        assert_eq!(b, t.sample(2));
        assert_ne!(a, b);
        assert_ne!(a, SimulationTick::new(43, 7).sample(1));
        assert_ne!(a, SimulationTick::new(42, 8).sample(1));
    }
    #[test]
    fn version_one_counter_samples_match_fixed_vectors() {
        assert_eq!(SimulationTick::ALGORITHM_VERSION, 1);
        for (seed, tick, stream, expected) in [
            (0u64, 0u64, 0u64, 15103174104884550459u64),
            (42u64, 7u64, 1u64, 16066625329349601690u64),
            (
                18446744073709551615u64,
                18446744073709551615u64,
                18446744073709551615u64,
                10546466698779905895u64,
            ),
        ] {
            assert_eq!(SimulationTick::new(seed, tick).sample(stream), expected);
        }
    }
}
