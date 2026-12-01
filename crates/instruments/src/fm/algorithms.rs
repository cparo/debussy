//! The FM synthesizer's 32 algorithms (`docs/architecture/instruments.md` "FM synthesizer",
//! ADR-0177): which operators modulate which, which are carriers, and where the feedback path
//! runs, after the classic six-operator topology (`docs/research/fm-synth-patents.md`, element 2).

/// Operators per voice.
pub(crate) const OPERATORS: usize = 6;

/// One algorithm. Operators are counted from 0 here (operator 1 is index 0); every modulator has
/// a higher index than the operator it modulates, so operators are computed from 6 down to 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Algorithm {
    /// For each operator, a mask of the operators modulating it: bit *j* for operator *j* + 1.
    pub modulators: [u8; OPERATORS],
    /// A mask of the carriers, the operators summed into the voice's output.
    pub carriers: u8,
    /// The feedback path: the operator whose output is fed back, and the operator it modulates.
    /// Equal for self-feedback.
    pub feedback: (usize, usize),
}

impl Algorithm {
    /// Whether operator `i` (from 0) is a carrier.
    pub fn is_carrier(&self, i: usize) -> bool {
        self.carriers & (1 << i) != 0
    }
}

/// A mask of operators numbered from 1.
const fn ops(list: &[u8]) -> u8 {
    let mut mask = 0;
    let mut n = 0;
    while n < list.len() {
        mask |= 1 << (list[n] - 1);
        n += 1;
    }
    mask
}

/// An algorithm from, for operators 1 to 6, the operators (numbered from 1) modulating each;
/// its carriers; and its feedback path from operator `from` to operator `to`.
const fn algorithm(modulators: [&[u8]; OPERATORS], carriers: &[u8], from: u8, to: u8) -> Algorithm {
    let mut masks = [0; OPERATORS];
    let mut i = 0;
    while i < OPERATORS {
        masks[i] = ops(modulators[i]);
        i += 1;
    }
    Algorithm {
        modulators: masks,
        carriers: ops(carriers),
        feedback: ((from - 1) as usize, (to - 1) as usize),
    }
}

const NONE: &[u8] = &[];

/// The 32 algorithms, algorithm 1 first.
pub(crate) const ALGORITHMS: [Algorithm; 32] = [
    algorithm([&[2], NONE, &[4], &[5], &[6], NONE], &[1, 3], 6, 6),
    algorithm([&[2], NONE, &[4], &[5], &[6], NONE], &[1, 3], 2, 2),
    algorithm([&[2], &[3], NONE, &[5], &[6], NONE], &[1, 4], 6, 6),
    algorithm([&[2], &[3], NONE, &[5], &[6], NONE], &[1, 4], 4, 6),
    algorithm([&[2], NONE, &[4], NONE, &[6], NONE], &[1, 3, 5], 6, 6),
    algorithm([&[2], NONE, &[4], NONE, &[6], NONE], &[1, 3, 5], 5, 6),
    algorithm([&[2], NONE, &[4, 5], NONE, &[6], NONE], &[1, 3], 6, 6),
    algorithm([&[2], NONE, &[4, 5], NONE, &[6], NONE], &[1, 3], 4, 4),
    algorithm([&[2], NONE, &[4, 5], NONE, &[6], NONE], &[1, 3], 2, 2),
    algorithm([&[2], &[3], NONE, &[5, 6], NONE, NONE], &[1, 4], 3, 3),
    algorithm([&[2], &[3], NONE, &[5, 6], NONE, NONE], &[1, 4], 6, 6),
    algorithm([&[2], NONE, &[4, 5, 6], NONE, NONE, NONE], &[1, 3], 2, 2),
    algorithm([&[2], NONE, &[4, 5, 6], NONE, NONE, NONE], &[1, 3], 6, 6),
    algorithm([&[2], NONE, &[4], &[5, 6], NONE, NONE], &[1, 3], 6, 6),
    algorithm([&[2], NONE, &[4], &[5, 6], NONE, NONE], &[1, 3], 2, 2),
    algorithm([&[2, 3, 5], NONE, &[4], NONE, &[6], NONE], &[1], 6, 6),
    algorithm([&[2, 3, 5], NONE, &[4], NONE, &[6], NONE], &[1], 2, 2),
    algorithm([&[2, 3, 4], NONE, NONE, &[5], &[6], NONE], &[1], 3, 3),
    algorithm([&[2], &[3], NONE, &[6], &[6], NONE], &[1, 4, 5], 6, 6),
    algorithm([&[3], &[3], NONE, &[5, 6], NONE, NONE], &[1, 2, 4], 3, 3),
    algorithm([&[3], &[3], NONE, &[6], &[6], NONE], &[1, 2, 4, 5], 3, 3),
    algorithm([&[2], NONE, &[6], &[6], &[6], NONE], &[1, 3, 4, 5], 6, 6),
    algorithm([NONE, &[3], NONE, &[6], &[6], NONE], &[1, 2, 4, 5], 6, 6),
    algorithm([NONE, NONE, &[6], &[6], &[6], NONE], &[1, 2, 3, 4, 5], 6, 6),
    algorithm([NONE, NONE, NONE, &[6], &[6], NONE], &[1, 2, 3, 4, 5], 6, 6),
    algorithm([NONE, &[3], NONE, &[5, 6], NONE, NONE], &[1, 2, 4], 6, 6),
    algorithm([NONE, &[3], NONE, &[5, 6], NONE, NONE], &[1, 2, 4], 3, 3),
    algorithm([&[2], NONE, &[4], &[5], NONE, NONE], &[1, 3, 6], 5, 5),
    algorithm([NONE, NONE, &[4], NONE, &[6], NONE], &[1, 2, 3, 5], 6, 6),
    algorithm([NONE, NONE, &[4], &[5], NONE, NONE], &[1, 2, 3, 6], 5, 5),
    algorithm([NONE, NONE, NONE, NONE, &[6], NONE], &[1, 2, 3, 4, 5], 6, 6),
    algorithm([NONE; OPERATORS], &[1, 2, 3, 4, 5, 6], 6, 6),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Carriers per algorithm, 1 to 32, from the reference chart.
    const CARRIERS: [u32; 32] = [
        2, 2, 2, 2, 3, 3, 2, 2, 2, 2, 2, 2, 2, 2, 2, 1, 1, 1, 3, 3, 4, 4, 4, 5, 5, 3, 3, 3, 4, 4,
        5, 6,
    ];

    #[test]
    fn test_algorithms_carrier_counts_match_the_reference() {
        for (n, a) in ALGORITHMS.iter().enumerate() {
            assert_eq!(a.carriers.count_ones(), CARRIERS[n], "algorithm {}", n + 1);
        }
        assert_eq!(ALGORITHMS[0].carriers.count_ones(), 2);
        assert_eq!(ALGORITHMS[31].carriers.count_ones(), 6);
    }

    #[test]
    fn test_algorithms_every_operator_is_a_carrier_or_a_modulator_exactly() {
        for (n, a) in ALGORITHMS.iter().enumerate() {
            for i in 0..OPERATORS {
                let modulates = a.modulators.iter().any(|m| m & (1 << i) != 0);
                assert!(
                    a.is_carrier(i) != modulates,
                    "algorithm {} operator {}",
                    n + 1,
                    i + 1
                );
                // Every modulator is computed before the operator it modulates.
                assert_eq!(
                    a.modulators[i] & ((1 << (i + 1)) - 1),
                    0,
                    "algorithm {}",
                    n + 1
                );
            }
        }
    }

    #[test]
    fn test_algorithms_feedback_runs_up_from_a_modulator_or_carrier() {
        for (n, a) in ALGORITHMS.iter().enumerate() {
            let (from, to) = a.feedback;
            assert!(from < OPERATORS && to < OPERATORS, "algorithm {}", n + 1);
            assert!(from <= to, "algorithm {}", n + 1);
        }
        assert_eq!(ALGORITHMS[3].feedback, (3, 5));
        assert_eq!(ALGORITHMS[5].feedback, (4, 5));
        assert_eq!(ALGORITHMS[31].feedback, (5, 5));
    }
}
