//! Writes a table as an Excel or CSV file. Texts come from the network, so none of them may be
//! taken for a formula.

use rust_xlsxwriter::{Format, Workbook, XlsxError};
use std::io;
use std::path::Path;

/// Excel allows no longer text in a cell.
const MAX_TEXT: usize = 32_767;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Table {
    pub name: String,
    pub head: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

/// A name that Excel accepts for a sheet.
fn sheet_name(name: &str) -> String {
    let allowed = |c: &char| !"[]:*?/\\'".contains(*c) && !c.is_control();
    let name: String = name.chars().filter(allowed).take(31).collect();
    if name.trim().is_empty() { "BS IP Scanner".into() } else { name }
}

pub fn xlsx(table: &Table) -> Result<Vec<u8>, XlsxError> {
    let mut book = Workbook::new();
    let sheet = book.add_worksheet();
    sheet.set_name(sheet_name(&table.name))?;
    let bold = Format::new().set_bold();
    for (column, title) in (0u16..).zip(&table.head) {
        sheet.write_string_with_format(0, column, title, &bold)?;
    }
    for (row, cells) in (1u32..).zip(&table.rows) {
        for (column, text) in (0u16..).zip(cells) {
            // Never `write`, which would make formulas and links.
            let text: String = text.chars().take(MAX_TEXT).collect();
            sheet.write_string(row, column, text)?;
        }
    }
    sheet.set_freeze_panes(1, 0)?;
    if let Some(last) = table.head.len().checked_sub(1) {
        sheet.autofilter(0, 0, table.rows.len() as u32, last as u16)?;
    }
    sheet.autofit();
    book.save_to_buffer()
}

fn csv_cell(text: &str) -> String {
    let is_formula = text.trim_start().starts_with(['=', '+', '-', '@']);
    let is_formula = is_formula || text.starts_with(['\t', '\r']);
    let text = if is_formula { format!("'{text}") } else { text.to_string() };
    match text.contains([',', ';', '"', '\n', '\r']) {
        true => format!("\"{}\"", text.replace('"', "\"\"")),
        false => text,
    }
}

/// UTF-8 with the mark at the start that Excel needs to read it as such.
pub fn csv(table: &Table) -> Vec<u8> {
    let mut out = String::from("\u{feff}");
    for cells in std::iter::once(&table.head).chain(&table.rows) {
        let cells: Vec<String> = cells.iter().map(|text| csv_cell(text)).collect();
        out += &cells.join(",");
        out += "\r\n";
    }
    out.into_bytes()
}

/// Writes CSV when the name of the file says so, otherwise Excel.
pub fn write(table: &Table, path: &Path) -> io::Result<()> {
    let is_csv = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("csv"));
    let data = if is_csv { csv(table) } else { xlsx(table).map_err(io::Error::other)? };
    std::fs::write(path, data)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> Table {
        let row = |cells: [&str; 2]| cells.map(String::from).to_vec();
        Table {
            name: "Thiết bị: [1/2]".into(),
            head: row(["IP", "Tên"]),
            rows: vec![
                row(["10.0.0.1", "=cmd|'/c calc'!A1"]),
                row(["10.0.0.2", "Máy \"kho\", tầng 2"]),
                row(["-1", "@SUM(A1)"]),
            ],
        }
    }

    #[test]
    fn csv_holds_no_formulas() {
        let text = String::from_utf8(csv(&table())).unwrap();
        let lines: Vec<&str> = text.split("\r\n").collect();
        assert_eq!(lines[0], "\u{feff}IP,Tên");
        assert_eq!(lines[1], "10.0.0.1,'=cmd|'/c calc'!A1");
        assert_eq!(lines[2], "10.0.0.2,\"Máy \"\"kho\"\", tầng 2\"");
        assert_eq!(lines[3], "'-1,'@SUM(A1)");
        assert_eq!(csv_cell(" =1"), "' =1");
    }

    #[test]
    fn excel_files_hold_text_only() {
        let data = xlsx(&table()).unwrap();
        assert!(data.starts_with(b"PK"));
        assert_eq!(sheet_name(&table().name), "Thiết bị 12");
        assert_eq!(sheet_name("//"), "BS IP Scanner");
        let mut long = table();
        long.rows.push(vec!["ế".repeat(40_000)]);
        xlsx(&long).unwrap();
        xlsx(&Table::default()).unwrap();
    }

    #[test]
    fn the_name_of_the_file_decides() {
        let folder = std::env::temp_dir().join(format!("bsip-export-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let read = |name: &str| {
            write(&table(), &folder.join(name)).unwrap();
            std::fs::read(folder.join(name)).unwrap()
        };
        assert!(read("a.CSV").starts_with("\u{feff}".as_bytes()));
        assert!(read("a.xlsx").starts_with(b"PK"));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
