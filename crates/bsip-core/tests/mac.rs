use bsip_core::mac::Mac;
use bsip_core::oui::{vendor, Table};

fn mac(text: &str) -> Mac {
    text.parse().unwrap()
}

#[test]
fn reads_the_usual_spellings() {
    for text in ["00:1D:AA:4F:12:08", "00-1d-aa-4f-12-08", "001d.aa4f.1208", "001DAA4F1208"] {
        assert_eq!(mac(text).to_string(), "00:1D:AA:4F:12:08");
    }
    for bad in ["", "00:1D:AA:4F:12", "00:1D:AA:4F:12:0G", "00:1D:AA:4F:12:08:09"] {
        assert!(bad.parse::<Mac>().is_err(), "{bad}");
    }
}

#[test]
fn only_addresses_of_one_device() {
    assert!(Mac::from_device([0; 6]).is_none());
    assert!(Mac::from_device([0xFF; 6]).is_none());
    assert!(Mac::from_device([0x01, 0, 0x5E, 0, 0, 1]).is_none());
    assert!(Mac::from_device([0, 0x1D, 0xAA, 1, 2, 3]).is_some());
}

#[test]
fn randomised_addresses() {
    assert!(mac("DA:A1:19:00:00:01").is_randomised());
    assert!(!mac("00:1D:AA:00:00:01").is_randomised());
    assert!(!mac("52:54:00:12:34:56").is_randomised(), "virtual machine");
    assert!(!mac("02:42:AC:11:00:02").is_randomised(), "container");
}

#[test]
fn the_longest_prefix_wins() {
    let table = Table::parse("70B3D5\tIEEE\n70B3D5123\tSmall Maker\n8C1F641\tMiddle Maker\n");
    assert_eq!(table.vendor(mac("70:B3:D5:12:30:01")), Some("Small Maker"));
    assert_eq!(table.vendor(mac("70:B3:D5:99:90:01")), Some("IEEE"));
    assert_eq!(table.vendor(mac("8C:1F:64:12:30:01")), Some("Middle Maker"));
    assert_eq!(table.vendor(mac("00:00:01:00:00:01")), None);
}

#[test]
fn the_built_in_table_knows_real_vendors() {
    assert!(vendor(mac("00:1D:AA:4F:12:08")).unwrap().contains("DrayTek"));
    assert!(vendor(mac("00:11:32:00:00:01")).unwrap().contains("Synology"));
    assert_eq!(vendor(mac("DA:A1:19:00:00:01")), None);
}
