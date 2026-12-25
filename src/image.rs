const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
fn png(bytes: &[u8]) -> bool {
    if !bytes.starts_with(PNG) || bytes.get(8..16) != Some(b"\x00\x00\x00\rIHDR") {
        return false;
    }
    let mut chunks = &bytes[8..];
    while chunks.len() >= 8 {
        match &chunks[4..8] {
            b"acTL" => return false,
            b"IDAT" => return true,
            _ => {}
        }
        let length = u32::from_be_bytes(chunks[..4].try_into().unwrap()) as usize;
        let Some(rest) = chunks.get(length.saturating_add(12)..) else {
            break;
        };
        chunks = rest;
    }
    true
}

fn bmp(bytes: &[u8]) -> bool {
    if !bytes.starts_with(b"BM") || bytes.len() < 26 {
        return false;
    }
    let u32_at = |i| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
    let size = u32_at(2);
    let pixel_offset = u32_at(10);
    let dib = u32_at(14);
    if (size != 0 && (size < 26 || pixel_offset >= size)) || pixel_offset < dib.saturating_add(14) {
        return false;
    }
    let planes = match dib {
        12 => 22,
        40..=124 if bytes.len() >= 30 => 26,
        _ => return false,
    };
    let u16_at = |i| u16::from_le_bytes(bytes[i..i + 2].try_into().unwrap());
    u16_at(planes) == 1 && matches!(u16_at(planes + 2), 1 | 4 | 8 | 16 | 24 | 32)
}

pub fn mime(bytes: &[u8]) -> Option<&'static str> {
    let bytes = &bytes[..bytes.len().min(4100)];
    if bytes.starts_with(b"\xff\xd8\xff") && bytes.get(3) != Some(&0xf7) {
        Some("image/jpeg")
    } else if png(bytes) {
        Some("image/png")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else if bmp(bytes) {
        Some("image/bmp")
    } else {
        None
    }
}

fn jpeg_segments(bytes: &[u8]) -> impl Iterator<Item = (u8, &[u8])> {
    let mut rest = bytes.strip_prefix(b"\xff\xd8").unwrap_or_default();
    std::iter::from_fn(move || {
        rest = rest.strip_prefix(b"\xff")?;
        while let Some(next) = rest.strip_prefix(b"\xff") {
            rest = next;
        }
        let (&marker, segment) = rest.split_first()?;
        if matches!(marker, 0xda | 0xd9) {
            return None;
        }
        let length = u16::from_be_bytes(segment.get(..2)?.try_into().ok()?) as usize;
        let payload = segment.get(2..length)?;
        rest = &segment[length..];
        Some((marker, payload))
    })
}

fn webp_exif(mut chunks: &[u8]) -> Option<&[u8]> {
    while let Some(header) = chunks.get(..8) {
        let length = u32::from_le_bytes(header[4..].try_into().ok()?) as usize;
        let body = chunks.get(8..)?;
        if &header[..4] == b"EXIF" {
            let tiff = body.get(..length)?;
            return Some(tiff.strip_prefix(b"Exif\0\0").unwrap_or(tiff));
        }
        chunks = body.get(length.checked_add(length % 2)?..)?;
    }
    None
}

pub(crate) fn exif_orientation(bytes: &[u8]) -> Option<u16> {
    let tiff = if bytes.starts_with(b"\xff\xd8") {
        jpeg_segments(bytes)
            .filter(|(marker, _)| *marker == 0xe1)
            .find_map(|(_, payload)| payload.strip_prefix(b"Exif\0\0"))
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        webp_exif(bytes.get(12..)?)
    } else {
        None
    }?;
    let little_endian = tiff.starts_with(b"II");
    let short = |data: &[u8]| {
        let bytes = [data[0], data[1]];
        if little_endian {
            u16::from_le_bytes(bytes)
        } else {
            u16::from_be_bytes(bytes)
        }
    };
    let offset = tiff.get(4..8)?.try_into().ok()?;
    let offset = if little_endian {
        u32::from_le_bytes(offset)
    } else {
        u32::from_be_bytes(offset)
    };
    let directory = tiff.get(offset as usize..)?;
    let count = short(directory.get(..2)?) as usize;
    directory[2..]
        .chunks_exact(12)
        .take(count)
        .find(|entry| short(entry) == 0x0112)
        .map(|entry| short(&entry[8..]))
}

pub(crate) fn orient(mut image: image_codec::RgbaImage, orientation: u16) -> image_codec::RgbaImage {
    use image_codec::imageops;
    image = match orientation {
        3 => imageops::rotate180(&image),
        5 | 6 => imageops::rotate90(&image),
        7 | 8 => imageops::rotate270(&image),
        _ => image,
    };
    if matches!(orientation, 2 | 5 | 7) {
        imageops::flip_horizontal_in_place(&mut image);
    } else if orientation == 4 {
        imageops::flip_vertical_in_place(&mut image);
    }
    image
}

pub(crate) fn encode_png(image: &image_codec::RgbaImage) -> Option<Vec<u8>> {
    use image_codec::{ColorType, ImageEncoder, codecs::png::PngEncoder};
    let mut bytes = Vec::new();
    PngEncoder::new(&mut bytes)
        .write_image(
            image.as_raw(),
            image.width(),
            image.height(),
            ColorType::Rgba8,
        )
        .ok()?;
    Some(bytes)
}

fn encode_jpeg(image: &image_codec::RgbaImage, quality: u8) -> Option<Vec<u8>> {
    use image_codec::{ColorType, codecs::jpeg::JpegEncoder};
    let mut bytes = Vec::new();
    JpegEncoder::new_with_quality(&mut bytes, quality)
        .encode(
            image.as_raw(),
            image.width(),
            image.height(),
            ColorType::Rgba8,
        )
        .ok()?;
    Some(bytes)
}

fn fits(bytes: &[u8], max_bytes: usize) -> bool {
    bytes.len().div_ceil(3).saturating_mul(4) < max_bytes
}

fn resize_pixels(
    image: &image_codec::RgbaImage,
    limits: &json::JsonValue,
    max_bytes: usize,
) -> Option<(Vec<u8>, &'static str, u32, u32)> {
    use image_codec::imageops::{FilterType, resize};
    let max_w = limits["maxWidth"].as_u32().unwrap_or(2000);
    let max_h = limits["maxHeight"].as_u32().unwrap_or(2000);
    let quality = limits["jpegQuality"].as_u32().unwrap_or(80).clamp(1, 100) as u8;
    let qualities = [quality, 85, 70, 55, 40];
    let (mut w, mut h) = image.dimensions();
    if w > max_w {
        h = ((f64::from(h) * f64::from(max_w) / f64::from(w)).round() as u32).max(1);
        w = max_w;
    }
    if h > max_h {
        w = ((f64::from(w) * f64::from(max_h) / f64::from(h)).round() as u32).max(1);
        h = max_h;
    }
    if w == 0 || h == 0 {
        return None;
    }
    loop {
        let resized = resize(image, w, h, FilterType::Lanczos3);
        if let Some(png) = encode_png(&resized).filter(|bytes| fits(bytes, max_bytes)) {
            return Some((png, "image/png", w, h));
        }
        for (index, &quality) in qualities.iter().enumerate() {
            if !qualities[..index].contains(&quality)
                && let Some(jpeg) =
                    encode_jpeg(&resized, quality).filter(|bytes| fits(bytes, max_bytes))
            {
                return Some((jpeg, "image/jpeg", w, h));
            }
        }
        if (w, h) == (1, 1) {
            return None;
        }
        w = (w - w.div_ceil(4)).max(1);
        h = (h - h.div_ceil(4)).max(1);
    }
}

pub(crate) const UNREADABLE: &str =
    "[Image omitted: the image could not be read; the file may be damaged or incomplete.]";

/// The most pixels decoded. A file of a few kilobytes can claim hundreds of millions, which take
/// gigabytes as RGBA and end the whole program when they are not there.
const MAX_PIXELS: u64 = 128_000_000;

/// Why an image is not decoded, from its header alone.
fn too_large(bytes: &[u8]) -> Option<String> {
    let reader = image_codec::io::Reader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let (width, height) = reader.into_dimensions().ok()?;
    (u64::from(width) * u64::from(height) > MAX_PIXELS).then(|| {
        format!("[Image omitted: it is {width}x{height}, more than {} megapixels. Scale it down first, then read it again.]", MAX_PIXELS / 1_000_000)
    })
}

pub struct ProcessedImage<'a> {
    pub mime: &'a str,
    pub encoded: Option<String>,
    pub hints: Vec<String>,
}

pub fn process<'a>(
    bytes: &[u8],
    mime: &'a str,
    limits: &json::JsonValue,
    resize: bool,
) -> ProcessedImage<'a> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use std::borrow::Cow;

    let source_mime = mime.split(';').next().unwrap_or_default().trim();
    let normalized_mime = match source_mime.to_ascii_lowercase().as_str() {
        "image/jpeg" | "image/jpg" => Some("image/jpeg"),
        "image/png" => Some("image/png"),
        "image/gif" => Some("image/gif"),
        "image/webp" => Some("image/webp"),
        _ => None,
    };
    let convert = normalized_mime.is_none();
    let mime = normalized_mime.unwrap_or(mime);
    let left_out = |why: String| ProcessedImage {
        mime,
        encoded: None,
        hints: vec![why],
    };
    if let Some(why) = too_large(bytes) {
        return left_out(why);
    }
    if !resize && !convert {
        // A damaged image is refused by the provider on every later request too.
        if image_codec::load_from_memory(bytes).is_err() {
            return left_out(UNREADABLE.into());
        }
        return ProcessedImage {
            mime,
            encoded: Some(STANDARD.encode(bytes)),
            hints: Vec::new(),
        };
    }
    let omitted = |conversion| ProcessedImage {
        mime,
        encoded: None,
        hints: vec![if conversion {
            "[Image omitted: could not be converted to a supported inline image format.]".into()
        } else {
            "[Image omitted: could not be resized below the inline image size limit.]".into()
        }],
    };
    let Ok(decoded) = image_codec::load_from_memory(bytes) else {
        // Bytes that start like an image are a damaged one, converted or not.
        return if convert && self::mime(bytes).is_none() {
            omitted(true)
        } else {
            left_out(UNREADABLE.into())
        };
    };
    let pixels = orient(decoded.into_rgba8(), exif_orientation(bytes).unwrap_or(1));
    let (normalized, normalized_mime) = if convert {
        let Some(png) = encode_png(&pixels) else {
            return omitted(true);
        };
        (Cow::Owned(png), "image/png")
    } else {
        (Cow::Borrowed(bytes), mime)
    };

    let (original_w, original_h) = pixels.dimensions();
    let max_bytes = limits["maxBytes"].as_usize().unwrap_or(4_718_592);
    let needs_resize = resize
        && (!fits(&normalized, max_bytes)
            || original_w > limits["maxWidth"].as_u32().unwrap_or(2000)
            || original_h > limits["maxHeight"].as_u32().unwrap_or(2000));
    let (data, output_mime, dimensions) = if needs_resize {
        let Some((data, format, w, h)) = resize_pixels(&pixels, limits, max_bytes) else {
            return omitted(false);
        };
        (Cow::Owned(data), format, Some((w, h)))
    } else {
        (normalized, normalized_mime, None)
    };
    let mut hints = Vec::new();
    if convert {
        hints.push(format!(
            "[Image converted from {} to {output_mime}.]",
            source_mime.to_ascii_lowercase()
        ));
    }
    if let Some((w, h)) = dimensions {
        let scale = f64::from(original_w) / f64::from(w);
        // At two decimal places only odd eighths are exact binary ties.
        let scale = if (scale * 8.0) % 2.0 == 1.0 {
            (scale * 100.0).round() / 100.0
        } else {
            scale
        };
        hints.push(format!(
            "[Image: original {original_w}x{original_h}, displayed at {w}x{h}. Multiply coordinates by {scale:.2} to map to original image.]"
        ));
    }
    ProcessedImage {
        mime: output_mime,
        encoded: Some(STANDARD.encode(data)),
        hints,
    }
}

pub(crate) fn decode_image_data(data: &str) -> Vec<u8> {
    use base64::{
        Engine, alphabet,
        engine::general_purpose::{GeneralPurpose, NO_PAD, STANDARD, STANDARD_NO_PAD},
    };
    if let Ok(bytes) = STANDARD
        .decode(data)
        .or_else(|_| STANDARD_NO_PAD.decode(data))
    {
        return bytes;
    }
    // Match Node's Buffer decoder when the base64 is not canonical.
    const COMPATIBLE: GeneralPurpose = GeneralPurpose::new(
        &alphabet::STANDARD,
        NO_PAD.with_decode_allow_trailing_bits(true),
    );
    let mut compact: Vec<_> = data
        .encode_utf16()
        .map(|unit| unit as u8)
        .take_while(|&byte| byte != b'=')
        .filter_map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'+' | b'/' => Some(byte),
            b'-' => Some(b'+'),
            b'_' => Some(b'/'),
            _ => None,
        })
        .collect();
    if compact.len() % 4 == 1 {
        compact.pop();
    }
    COMPATIBLE.decode(compact).expect("normalized base64")
}

pub(crate) fn normalize_tool_result_images(
    content: &mut json::JsonValue,
    limits: &json::JsonValue,
    resize: bool,
) {
    use json::object;

    let json::JsonValue::Array(blocks) = content else {
        return;
    };
    let mut normalized = Vec::with_capacity(blocks.len());
    for block in std::mem::take(blocks) {
        if block["type"] != "image" {
            normalized.push(block);
            continue;
        }
        let (Some(data), Some(mime)) = (block["data"].as_str(), block["mimeType"].as_str()) else {
            normalized.push(block);
            continue;
        };
        let bytes = decode_image_data(data);
        let processed = process(&bytes, mime, limits, resize);
        let Some(encoded) = processed.encoded else {
            // One too large to decode is too large to send; anything else is passed on as it is.
            match too_large(&bytes) {
                Some(why) => normalized.push(object! {"type":"text",text:why}),
                None => normalized.push(block),
            }
            continue;
        };
        if encoded == data && processed.mime == mime && processed.hints.is_empty() {
            normalized.push(block);
            continue;
        }
        normalized.push(object! {"type":"image",data:encoded,mimeType:processed.mime});
        if !processed.hints.is_empty() {
            normalized.push(object! {"type":"text",text:processed.hints.join("\n")});
        }
    }
    *blocks = normalized;
}

pub fn read_blocks(
    bytes: &[u8],
    mime: &str,
    model: &json::JsonValue,
    resize: bool,
) -> json::JsonValue {
    use json::{array, object};
    let mut image = process(
        bytes,
        mime,
        &model["inputLimits"]["images"]["resize"],
        resize,
    );
    if !model["input"].members().any(|v| v == "image") {
        image.hints.push(
            "[Current model does not support images. The image will be omitted from this request.]"
                .into(),
        );
    }
    let mut description = format!("Read image file [{}]", image.mime);
    for hint in image.hints {
        description.push('\n');
        description.push_str(&hint);
    }
    let mut result = array![object! {"type":"text",text:description.as_str()}];
    if let Some(data) = image.encoded {
        result
            .push(object! {"type":"image",mimeType:image.mime,data:data})
            .expect("array");
    }
    result
}

#[cfg(test)]
mod tests {
    use super::{
        decode_image_data, encode_jpeg, encode_png, exif_orientation, mime,
        normalize_tool_result_images, read_blocks, resize_pixels,
    };

    #[test]
    fn image_base64_accepts_wrapped_url_safe_and_partial_input() {
        for (input, expected) in [
            ("Y! W\nJj=ignored", &b"abc"[..]),
            ("+_8", &b"\xfb\xff"[..]),
            ("YR", &b"a"[..]),
            ("YWJjR", &b"abc"[..]),
            ("Y\u{141}Q==", &b"\x60\x04"[..]),
            ("!", &b""[..]),
        ] {
            assert_eq!(decode_image_data(input), expected, "{input:?}");
        }
    }

    #[test]
    fn a_small_file_claiming_a_huge_image_is_not_decoded() {
        // A PNG header for 22000x22000 and no pixels: the size alone refuses it.
        let mut png = super::PNG.to_vec();
        let header = [b"IHDR".as_slice(), &22_000_u32.to_be_bytes(), &22_000_u32.to_be_bytes(), &[1, 0, 0, 0, 0]].concat();
        png.extend(13_u32.to_be_bytes());
        png.extend(&header);
        png.extend(crc32(&header).to_be_bytes());
        png.extend([0, 0, 0, 0, b'I', b'D', b'A', b'T', 0x35, 0xaf, 0x06, 0x1e]);
        let model = json::object! {input: ["text", "image"]};
        for resize in [true, false] {
            let blocks = read_blocks(&png, "image/png", &model, resize);
            assert_eq!(blocks.len(), 1, "{blocks}");
            assert!(blocks[0]["text"].as_str().unwrap().contains("22000x22000"), "{blocks}");
        }
        use base64::{Engine, engine::general_purpose::STANDARD};
        let mut content = json::array![json::object! {"type":"image",mimeType:"image/png",data:STANDARD.encode(&png)}];
        normalize_tool_result_images(&mut content, &json::JsonValue::Null, true);
        assert_eq!(content[0]["type"], "text", "{content}");
    }

    fn crc32(bytes: &[u8]) -> u32 {
        !bytes.iter().fold(!0_u32, |crc, &byte| {
            (0..8).fold(crc ^ u32::from(byte), |crc, _| (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg()))
        })
    }

    #[test]
    fn a_very_thin_image_is_scaled_to_one_pixel_high() {
        let pixels = image_codec::RgbaImage::from_pixel(5000, 1, image_codec::Rgba([0, 0, 0, 255]));
        let blocks = read_blocks(&encode_png(&pixels).unwrap(), "image/png", &json::object! {input: ["image"]}, true);
        assert_eq!(blocks.len(), 2, "{blocks}");
        assert!(blocks[0]["text"].as_str().unwrap().contains("displayed at 2000x1"), "{blocks}");
    }

    #[test]
    fn a_damaged_image_is_not_sent_when_resizing_is_off() {
        let pixels = image_codec::RgbaImage::from_pixel(4, 4, image_codec::Rgba([0, 0, 0, 255]));
        let png = encode_png(&pixels).unwrap();
        let model = json::object! {input: ["image"]};
        assert_eq!(read_blocks(&png, "image/png", &model, false).len(), 2);
        let blocks = read_blocks(&png[..50], "image/png", &model, false);
        assert_eq!(blocks.len(), 1, "{blocks}");
        assert!(blocks[0]["text"].as_str().unwrap().contains("damaged"), "{blocks}");
    }

    #[test]
    fn normalizes_tool_images_without_discarding_failed_conversions() {
        use base64::{Engine, engine::general_purpose::STANDARD};
        use json::{array, object};

        let pixels = image_codec::RgbaImage::from_pixel(4, 2, image_codec::Rgba([0, 0, 0, 255]));
        let original = encode_png(&pixels).unwrap();
        let encoded = format!(" \n{}\n", STANDARD.encode(original));
        let undecodable = object! {"type":"image",mimeType:"image/png", data:"bm90LWFuLWltYWdl"};
        let mut content = array![
            object! {"type":"text",text:"before"},
            object! {"type":"image",mimeType:"image/png",data:encoded.as_str()},
            undecodable.clone(),
            object! {"type":"text",text:"after"},
        ];
        normalize_tool_result_images(&mut content, &object! {maxWidth:2}, true);
        let resized = STANDARD
            .decode(content[1]["data"].as_str().unwrap())
            .unwrap();
        assert_eq!(image_codec::load_from_memory(&resized).unwrap().width(), 2);
        assert_eq!(content[0]["text"], "before");
        assert_eq!(
            content[2]["text"],
            "[Image: original 4x2, displayed at 2x1. Multiply coordinates by 2.00 to map to original image.]"
        );
        assert_eq!(content[3], undecodable);
        assert_eq!(content[4]["text"], "after");
    }

    #[test]
    fn read_image_coordinate_hints_match_pi_at_decimal_rounding_ties() {
        let image = image_codec::RgbaImage::from_pixel(13, 8, image_codec::Rgba([0, 0, 0, 255]));
        let png = encode_png(&image).unwrap();
        let model =
            json::object! {input:["text","image"],inputLimits:{images:{resize:{maxWidth:8}}}};
        let result = read_blocks(&png, "image/png", &model, true);
        assert_eq!(
            result[0]["text"],
            "Read image file [image/png]\n[Image: original 13x8, displayed at 8x5. Multiply coordinates by 1.63 to map to original image.]"
        );
        assert_eq!(result[1]["mimeType"], "image/png");
    }

    #[test]
    fn jpeg_quality_retries_keep_the_dimensions_when_a_lower_quality_fits() {
        let mut noise = 9876u32;
        let image = image_codec::RgbaImage::from_fn(96, 64, |_, _| {
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            let [r, g, b, _] = noise.to_le_bytes();
            image_codec::Rgba([r, g, b, 255])
        });
        let expected = encode_jpeg(&image, 70).unwrap();
        let cap = expected.len().div_ceil(3) * 4;
        let result = resize_pixels(&image, &json::object! {jpegQuality:90}, cap + 1).unwrap();
        assert_eq!(result, (expected, "image/jpeg", 96, 64));
        let smaller = resize_pixels(&image, &json::object! {jpegQuality:90}, cap).unwrap();
        assert_ne!(smaller.0, result.0);
        assert_eq!((smaller.1, smaller.2, smaller.3), ("image/jpeg", 96, 64));
    }

    #[test]
    fn webp_exif_follows_padded_chunks_and_reads_big_endian_tiff() {
        let mut webp = b"RIFF\0\0\0\0WEBPJUNK\x01\0\0\0x\0EXIF".to_vec();
        let tiff = b"MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x08\0\0";
        webp.extend_from_slice(&(tiff.len() as u32).to_le_bytes());
        webp.extend_from_slice(tiff);
        assert_eq!(exif_orientation(&webp), Some(8));
        webp.pop();
        assert_eq!(exif_orientation(&webp), None);
    }

    #[test]
    fn sniffs_content_instead_of_filename() {
        for (input, expected) in [
            (&b"GIF89a"[..], Some("image/gif")),
            (b"RIFF----WEBP", Some("image/webp")),
            (b"RIFF----AVI ", None),
            (b"\xff\xd8\xff\xf7", None),
            (b"\xff\xd8\xff\xe0", Some("image/jpeg")),
            (b"BM", None),
        ] {
            assert_eq!(mime(input), expected)
        }
    }
    #[test]
    fn excludes_animated_png() {
        let mut file = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        file.extend([0; 17]);
        assert_eq!(mime(&file), Some("image/png"));
        file.extend(b"\0\0\0\x08acTL");
        assert_eq!(mime(&file), None);
    }
}
