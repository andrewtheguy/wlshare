use super::*;

#[test]
fn an_answer_has_the_documented_layout() {
    assert_eq!(answer(true), [0xE9, 1]);
    assert_eq!(answer(false), [0xE9, 0]);
    assert_eq!(parse(&[0xE9, 1, 0xFF]), Some((true, 2)));
    assert_eq!(parse(&[0xE9, 0]), Some((false, 2)));
    assert_eq!(parse(&[0xE9, 7]), Some((false, 2)));
    assert_eq!(parse(&[0xE9]), None);
}
