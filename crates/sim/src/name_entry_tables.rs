//! Letters of the name entry panels (western languages).

/// Columns and rows of a panel.
pub const COLUMNS: usize = 16;
pub const ROWS: usize = 6;
/// Titles of the panels.
pub const TITLES: [&str; 3] = ["ABC", "ÀÁÂ", "#+="];

/// The panels, row by row: letters, accented letters, symbols.
pub const PANELS: [[&str; ROWS]; 3] = [
    [
        "ABCDEFGHIJKLMNOP",
        "QRSTUVWXYZ      ",
        "abcdefghijklmnop",
        "qrstuvwxyz      ",
        "0123456789      ",
        "                ",
    ],
    [
        "ÀÁÂÄÃÉÈÊÍÌÎÑÓÒÔÖ",
        "ÕßÚÙÛÜ          ",
        "áàâäâéèêíìîñóòôö",
        "õßúùûü          ",
        "0123456789      ",
        "                ",
    ],
    [
        ",.'¡!¿?@#$%^&() ",
        "[]<>;:+-_*/=¥|~ ",
        "0123456789      ",
        "                ",
        "                ",
        "                ",
    ],
];
