//! Hand-made digits for the smallest tray icon, where font text blurs.

pub const HEIGHT: usize = 9;

/// Rows from the top; the leftmost pixel is the highest of the 4 bits.
const DIGITS: [[u8; HEIGHT]; 10] = [
    [
        0b0110, 0b1001, 0b1001, 0b1001, 0b1001, 0b1001, 0b1001, 0b1001, 0b0110,
    ],
    [
        0b0010, 0b0110, 0b1010, 0b0010, 0b0010, 0b0010, 0b0010, 0b0010, 0b0010,
    ],
    [
        0b0110, 0b1001, 0b0001, 0b0001, 0b0010, 0b0100, 0b1000, 0b1000, 0b1111,
    ],
    [
        0b0110, 0b1001, 0b0001, 0b0001, 0b0110, 0b0001, 0b0001, 0b1001, 0b0110,
    ],
    [
        0b0001, 0b0011, 0b0011, 0b0101, 0b0101, 0b1001, 0b1111, 0b0001, 0b0001,
    ],
    [
        0b1111, 0b1000, 0b1000, 0b1110, 0b1001, 0b0001, 0b0001, 0b1001, 0b0110,
    ],
    [
        0b0110, 0b1001, 0b1000, 0b1110, 0b1001, 0b1001, 0b1001, 0b1001, 0b0110,
    ],
    [
        0b1111, 0b0001, 0b0001, 0b0010, 0b0010, 0b0010, 0b0100, 0b0100, 0b0100,
    ],
    [
        0b0110, 0b1001, 0b1001, 0b1001, 0b0110, 0b1001, 0b1001, 0b1001, 0b0110,
    ],
    [
        0b0110, 0b1001, 0b1001, 0b1001, 0b0111, 0b0001, 0b0001, 0b1001, 0b0110,
    ],
];

/// Whether the 16-pixel icon has a digit at (x, y), with y counted from the
/// top of the digits. Two digits are drawn bold; 100 has to be slim.
pub fn covers(number: u8, x: usize, y: usize) -> bool {
    if y >= HEIGHT {
        return false;
    }
    // Digit, its left edge, and how many pixels wide each stroke is.
    let placed: &[(u8, usize)] = match number {
        0..=9 => &[(number, 5)],
        10..=99 => &[(number / 10, 2), (number % 10, 9)],
        _ => &[(1, 1), (0, 5), (0, 10)],
    };
    let bold = number < 100;
    let is_set =
        |digit: u8, column: usize| column < 4 && DIGITS[digit as usize][y] >> (3 - column) & 1 == 1;
    placed.iter().any(|&(digit, left)| {
        x >= left && is_set(digit, x - left) || bold && x > left && is_set(digit, x - left - 1)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_stay_clear_of_the_ear_cups() {
        for number in 0..=100 {
            let columns: Vec<usize> = (0..20)
                .filter(|&x| (0..12).any(|y| covers(number, x, y)))
                .collect();
            assert!(!columns.is_empty());
            assert!(
                columns.iter().all(|x| (1..15).contains(x)),
                "{number}: {columns:?}"
            );
        }
    }

    #[test]
    fn every_number_looks_different() {
        let shape = |n| {
            (0..HEIGHT * 16)
                .map(|i| covers(n, i % 16, i / 16))
                .collect::<Vec<_>>()
        };
        let shapes: std::collections::HashSet<_> = (0..=100).map(shape).collect();
        assert_eq!(shapes.len(), 101);
    }
}
