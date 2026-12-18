use super::*;

#[test]
fn a_pointer_has_the_documented_layout() {
    let bytes = [
        0xE8, 0b101, 0, 0, 0xFF, 0xFF, 0xFF, 0xFD, 0x00, 0x01, 0x11, 0x70,
    ];
    assert_eq!(pointer(0b101, -3, 70_000), bytes);
    let mut more = bytes.to_vec();
    more.push(0xFF);
    assert_eq!(parse(&more), Some(((0b101, -3, 70_000), 12)));
    assert_eq!(parse(&pointer(0, 1, 1)[..11]), None);
}
