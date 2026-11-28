use super::*;
#[test]
fn untrusted_comment_lengths_and_setup_expansion_fail_before_codec_allocation() {
    let mut comment_bytes = b"\x03vorbis".to_vec();
    comment_bytes.extend(u32::MAX.to_le_bytes());
    assert!(comment(&comment_bytes).is_err());
    let mut data = b"\x03vorbis".to_vec();
    data.extend(0u32.to_le_bytes());
    data.extend(u32::MAX.to_le_bytes());
    assert!(matches!(comment(&data), Err(StreamError::Limit(_))));
    let mut setup = b"\x05vorbis".to_vec();
    setup.push(0);
    setup.extend([0x42, 0x43, 0x56]);
    setup.extend(1u16.to_le_bytes());
    setup.extend([255, 255, 255]);
    assert!(matches!(
        setup_resources(&setup),
        Err(StreamError::Limit(_))
    ));
    assert_eq!(lookup_values(81, 4), 3);
    assert_eq!(lookup_values(80, 4), 2);
}
