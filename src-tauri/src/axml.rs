//! Pure-Rust decoder for Android compiled binary XML (AXML, ResXMLTree).
//! Supports both UTF-8 (aapt2) and UTF-16 (aapt) string pools, namespace declarations,
//! typed resource values (references, booleans, ints, floats, colors, dimensions, fractions),
//! and strict bounds against malformed or adversarial files.

const RES_STRING_POOL_TYPE: u16 = 0x0001;
const RES_XML_TYPE: u16 = 0x0003;
const RES_XML_START_NAMESPACE_TYPE: u16 = 0x0100;
const RES_XML_END_NAMESPACE_TYPE: u16 = 0x0101;
const RES_XML_START_ELEMENT_TYPE: u16 = 0x0102;
const RES_XML_END_ELEMENT_TYPE: u16 = 0x0103;
const RES_XML_CDATA_TYPE: u16 = 0x0104;
const RES_XML_RESOURCE_MAP_TYPE: u16 = 0x0180;

const UTF8_FLAG: u32 = 1 << 8;
const NO_ENTRY: u32 = 0xFFFF_FFFF;
const MAX_STRINGS: usize = 200_000;
const MAX_OUTPUT_BYTES: usize = 1024 * 1024;

fn u16_le(data: &[u8], off: usize) -> Option<u16> {
    let slice = data.get(off..off + 2)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

fn u32_le(data: &[u8], off: usize) -> Option<u32> {
    let slice = data.get(off..off + 4)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_utf8_len(data: &[u8], pos: &mut usize) -> Option<usize> {
    let first = *data.get(*pos)? as usize;
    *pos += 1;
    if first & 0x80 != 0 {
        let second = *data.get(*pos)? as usize;
        *pos += 1;
        Some(((first & 0x7f) << 8) | second)
    } else {
        Some(first)
    }
}

fn read_utf16_len(data: &[u8], pos: &mut usize) -> Option<usize> {
    let first = u16_le(data, *pos)? as usize;
    *pos += 2;
    if first & 0x8000 != 0 {
        let second = u16_le(data, *pos)? as usize;
        *pos += 2;
        Some(((first & 0x7fff) << 16) | second)
    } else {
        Some(first)
    }
}

fn parse_string_pool(chunk: &[u8], header_size: usize) -> Result<Vec<String>, String> {
    if header_size < 28 || chunk.len() < header_size {
        return Err("AXML 字符串池头部不完整。".into());
    }
    let string_count = u32_le(chunk, 8).ok_or("AXML 字符串池损坏。")? as usize;
    let flags = u32_le(chunk, 16).ok_or("AXML 字符串池损坏。")?;
    let strings_start = u32_le(chunk, 20).ok_or("AXML 字符串池损坏。")? as usize;

    if string_count > MAX_STRINGS {
        return Err("AXML 字符串数量超出安全上限。".into());
    }
    let offsets_end = header_size
        .checked_add(string_count.saturating_mul(4))
        .ok_or("AXML 字符串偏移表溢出。")?;
    if offsets_end > chunk.len() || strings_start > chunk.len() {
        return Err("AXML 字符串池越界。".into());
    }

    let is_utf8 = (flags & UTF8_FLAG) != 0;
    let mut strings = Vec::with_capacity(string_count.min(4096));

    for i in 0..string_count {
        let rel = u32_le(chunk, header_size + i * 4).ok_or("AXML 偏移读取失败。")? as usize;
        let mut pos = match strings_start.checked_add(rel) {
            Some(p) if p < chunk.len() => p,
            _ => {
                strings.push(String::new());
                continue;
            }
        };
        if is_utf8 {
            let _utf16_chars = read_utf8_len(chunk, &mut pos);
            let Some(byte_len) = read_utf8_len(chunk, &mut pos) else {
                strings.push(String::new());
                continue;
            };
            let end = pos.saturating_add(byte_len).min(chunk.len());
            strings.push(String::from_utf8_lossy(&chunk[pos..end]).into_owned());
        } else {
            let Some(units) = read_utf16_len(chunk, &mut pos) else {
                strings.push(String::new());
                continue;
            };
            let bytes_len = units.saturating_mul(2);
            let end = pos.saturating_add(bytes_len).min(chunk.len());
            let mut code_units = Vec::with_capacity((end - pos) / 2);
            let mut cursor = pos;
            while cursor + 2 <= end {
                code_units.push(u16::from_le_bytes([chunk[cursor], chunk[cursor + 1]]));
                cursor += 2;
            }
            strings.push(String::from_utf16_lossy(&code_units));
        }
    }

    Ok(strings)
}

fn common_android_attr(res_id: u32) -> Option<&'static str> {
    match res_id {
        0x0101_0000 => Some("theme"),
        0x0101_0001 => Some("label"),
        0x0101_0002 => Some("icon"),
        0x0101_0003 => Some("name"),
        0x0101_0004 => Some("manageSpaceActivity"),
        0x0101_0006 => Some("permission"),
        0x0101_000e => Some("enabled"),
        0x0101_000f => Some("debuggable"),
        0x0101_0010 => Some("exported"),
        0x0101_0011 => Some("process"),
        0x0101_0014 => Some("launchMode"),
        0x0101_001e => Some("screenOrientation"),
        0x0101_001f => Some("configChanges"),
        0x0101_0020 => Some("description"),
        0x0101_0024 => Some("value"),
        0x0101_0025 => Some("resource"),
        0x0101_020c => Some("minSdkVersion"),
        0x0101_021b => Some("versionCode"),
        0x0101_021c => Some("versionName"),
        0x0101_0270 => Some("targetSdkVersion"),
        0x0101_0280 => Some("allowBackup"),
        0x0101_03ea => Some("extractNativeLibs"),
        0x0101_04ec => Some("roundIcon"),
        0x0101_0572 => Some("compileSdkVersion"),
        0x0101_0573 => Some("compileSdkVersionCodename"),
        _ => None,
    }
}

fn complex_to_float(complex: u32) -> f64 {
    const RADIX_MULTS: [f64; 4] = [
        1.0 / (1u64 << 8) as f64,
        1.0 / (1u64 << 15) as f64,
        1.0 / (1u64 << 23) as f64,
        1.0 / (1u64 << 31) as f64,
    ];
    let mantissa = (complex as i32) & !0xff;
    let radix = ((complex >> 4) & 0x3) as usize;
    (mantissa as f64) * RADIX_MULTS[radix]
}

fn format_float(v: f64) -> String {
    if (v - v.round()).abs() < 1e-6 {
        format!("{}", v.round() as i64)
    } else {
        let s = format!("{v:.4}");
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

fn format_typed_value(
    value_type: u8,
    data: u32,
    raw_idx: u32,
    strings: &[String],
) -> String {
    match value_type {
        0x00 => String::new(),
        0x01 => {
            if data == 0 {
                "@null".into()
            } else if data >> 24 == 0x01 {
                format!("@android:0x{data:08x}")
            } else {
                format!("@0x{data:08x}")
            }
        }
        0x02 => {
            if data >> 24 == 0x01 {
                format!("?android:0x{data:08x}")
            } else {
                format!("?0x{data:08x}")
            }
        }
        0x03 => {
            let idx = if data != NO_ENTRY { data } else { raw_idx };
            strings
                .get(idx as usize)
                .cloned()
                .unwrap_or_default()
        }
        0x04 => format_float(f32::from_bits(data) as f64),
        0x05 => {
            const UNITS: [&str; 6] = ["px", "dp", "sp", "pt", "in", "mm"];
            let unit = UNITS.get((data & 0x0f) as usize).copied().unwrap_or("");
            format!("{}{unit}", format_float(complex_to_float(data)))
        }
        0x06 => {
            let unit = if (data & 0x0f) == 1 { "%p" } else { "%" };
            format!("{}{unit}", format_float(complex_to_float(data) * 100.0))
        }
        0x10 => format!("{}", data as i32),
        0x11 => format!("0x{data:x}"),
        0x12 => {
            if data != 0 {
                "true".into()
            } else {
                "false".into()
            }
        }
        0x1c | 0x1e => format!("#{data:08x}"),
        0x1d | 0x1f => format!("#{:06x}", data & 0x00ff_ffff),
        _ => {
            if raw_idx != NO_ENTRY {
                if let Some(s) = strings.get(raw_idx as usize) {
                    return s.clone();
                }
            }
            format!("0x{data:x}")
        }
    }
}

fn escape_xml_attr(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            '\t' => out.push_str("&#9;"),
            c => out.push(c),
        }
    }
    out
}

fn escape_xml_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c => out.push(c),
        }
    }
    out
}

fn lookup_str<'a>(strings: &'a [String], idx: u32) -> &'a str {
    if idx == NO_ENTRY {
        ""
    } else {
        strings.get(idx as usize).map(String::as_str).unwrap_or("")
    }
}

fn find_prefix<'a>(ns_stack: &'a [(String, String)], uri: &str) -> Option<&'a str> {
    if uri.is_empty() {
        return None;
    }
    ns_stack
        .iter()
        .rev()
        .find(|(_, u)| u == uri)
        .map(|(p, _)| p.as_str())
        .filter(|p| !p.is_empty())
}

/// Decode compiled Android binary XML bytes into readable, indented XML text.
/// Returns `(xml_text, truncated)`.
pub fn decode(data: &[u8]) -> Result<(String, bool), String> {
    decode_with_limit(data, MAX_OUTPUT_BYTES)
}

/// Decode compiled Android binary XML bytes with a caller-supplied output limit.
pub fn decode_with_limit(data: &[u8], max_output_bytes: usize) -> Result<(String, bool), String> {
    if data.len() < 8 {
        return Err("不是有效的 Android 二进制 XML（文件过短）。".into());
    }
    let root_type = u16_le(data, 0).ok_or("AXML 头部损坏。")?;
    let root_header = u16_le(data, 2).ok_or("AXML 头部损坏。")? as usize;
    let root_size = u32_le(data, 4).ok_or("AXML 头部损坏。")? as usize;
    if root_type != RES_XML_TYPE || root_header < 8 || root_header > data.len() {
        return Err("不是有效的 Android 二进制 XML。".into());
    }
    let end = root_size.min(data.len());

    let mut strings: Vec<String> = Vec::new();
    let mut res_ids: Vec<u32> = Vec::new();
    let mut ns_stack: Vec<(String, String)> = Vec::new();
    let mut pending_ns: Vec<(String, String)> = Vec::new();
    let mut open_tags: Vec<(String, bool)> = Vec::new(); // (qualified_name, has_children)

    let mut out = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
    let mut truncated = false;
    let mut offset = root_header;

    while offset + 8 <= end {
        let chunk_type = u16_le(data, offset).unwrap();
        let header_size = u16_le(data, offset + 2).unwrap() as usize;
        let chunk_size = u32_le(data, offset + 4).unwrap() as usize;
        if header_size < 8 || chunk_size < header_size {
            break;
        }
        let next = match offset.checked_add(chunk_size) {
            Some(n) if n <= end => n,
            _ => break,
        };
        let chunk = &data[offset..next];

        match chunk_type {
            RES_STRING_POOL_TYPE => {
                strings = parse_string_pool(chunk, header_size)?;
            }
            RES_XML_RESOURCE_MAP_TYPE => {
                let mut p = header_size;
                while p + 4 <= chunk.len() {
                    res_ids.push(u32_le(chunk, p).unwrap());
                    p += 4;
                }
            }
            RES_XML_START_NAMESPACE_TYPE => {
                if header_size + 8 <= chunk.len() {
                    let prefix = lookup_str(&strings, u32_le(chunk, header_size).unwrap()).to_owned();
                    let uri = lookup_str(&strings, u32_le(chunk, header_size + 4).unwrap()).to_owned();
                    ns_stack.push((prefix.clone(), uri.clone()));
                    pending_ns.push((prefix, uri));
                }
            }
            RES_XML_END_NAMESPACE_TYPE => {
                if header_size + 8 <= chunk.len() {
                    let prefix = lookup_str(&strings, u32_le(chunk, header_size).unwrap());
                    let uri = lookup_str(&strings, u32_le(chunk, header_size + 4).unwrap());
                    if let Some(pos) = ns_stack.iter().rposition(|(p, u)| p == prefix && u == uri) {
                        ns_stack.remove(pos);
                    }
                }
            }
            RES_XML_START_ELEMENT_TYPE => {
                if header_size + 20 > chunk.len() {
                    offset = next;
                    continue;
                }
                if let Some((_, has_children)) = open_tags.last_mut() {
                    if !*has_children {
                        out.push_str(">\n");
                        *has_children = true;
                    }
                }
                let ns_uri = lookup_str(&strings, u32_le(chunk, header_size).unwrap());
                let raw_name = lookup_str(&strings, u32_le(chunk, header_size + 4).unwrap());
                let tag_name = if let Some(p) = find_prefix(&ns_stack, ns_uri) {
                    format!("{p}:{raw_name}")
                } else {
                    raw_name.to_owned()
                };

                let attr_start = u16_le(chunk, header_size + 8).unwrap() as usize;
                let attr_size = u16_le(chunk, header_size + 10).unwrap() as usize;
                let attr_count = u16_le(chunk, header_size + 12).unwrap() as usize;

                let depth = open_tags.len();
                for _ in 0..depth {
                    out.push_str("  ");
                }
                out.push('<');
                out.push_str(&tag_name);

                let multiline = pending_ns.len() + attr_count > 1;
                let attr_indent = "  ".repeat(depth + 1);

                for (prefix, uri) in pending_ns.drain(..) {
                    if multiline {
                        out.push('\n');
                        out.push_str(&attr_indent);
                    } else {
                        out.push(' ');
                    }
                    if prefix.is_empty() {
                        out.push_str("xmlns=\"");
                    } else {
                        out.push_str("xmlns:");
                        out.push_str(&prefix);
                        out.push_str("=\"");
                    }
                    out.push_str(&escape_xml_attr(&uri));
                    out.push('"');
                }

                if attr_size >= 20 {
                    let base = header_size.saturating_add(attr_start);
                    for i in 0..attr_count {
                        let a_off = match base.checked_add(i.saturating_mul(attr_size)) {
                            Some(v) if v + 20 <= chunk.len() => v,
                            _ => break,
                        };
                        let a_ns_idx = u32_le(chunk, a_off).unwrap();
                        let a_name_idx = u32_le(chunk, a_off + 4).unwrap();
                        let a_raw_idx = u32_le(chunk, a_off + 8).unwrap();
                        let val_type = chunk[a_off + 15];
                        let val_data = u32_le(chunk, a_off + 16).unwrap();

                        let a_ns_uri = lookup_str(&strings, a_ns_idx);
                        let mut a_name = lookup_str(&strings, a_name_idx).to_owned();
                        if a_name.is_empty() {
                            if let Some(&rid) = res_ids.get(a_name_idx as usize) {
                                a_name = common_android_attr(rid)
                                    .map(str::to_owned)
                                    .unwrap_or_else(|| format!("attr_0x{rid:08x}"));
                            } else {
                                a_name = "attr".into();
                            }
                        }
                        let full_attr = if let Some(p) = find_prefix(&ns_stack, a_ns_uri) {
                            format!("{p}:{a_name}")
                        } else if a_ns_uri == "http://schemas.android.com/apk/res/android" {
                            format!("android:{a_name}")
                        } else {
                            a_name
                        };
                        let val = format_typed_value(val_type, val_data, a_raw_idx, &strings);

                        if multiline {
                            out.push('\n');
                            out.push_str(&attr_indent);
                        } else {
                            out.push(' ');
                        }
                        out.push_str(&full_attr);
                        out.push_str("=\"");
                        out.push_str(&escape_xml_attr(&val));
                        out.push('"');
                    }
                }

                open_tags.push((tag_name, false));
            }
            RES_XML_END_ELEMENT_TYPE => {
                if let Some((tag_name, has_children)) = open_tags.pop() {
                    if !has_children {
                        out.push_str(" />\n");
                    } else {
                        for _ in 0..open_tags.len() {
                            out.push_str("  ");
                        }
                        out.push_str("</");
                        out.push_str(&tag_name);
                        out.push_str(">\n");
                    }
                }
            }
            RES_XML_CDATA_TYPE => {
                if header_size + 4 <= chunk.len() {
                    let text = lookup_str(&strings, u32_le(chunk, header_size).unwrap());
                    if !text.trim().is_empty() {
                        if let Some((_, has_children)) = open_tags.last_mut() {
                            if !*has_children {
                                out.push_str(">\n");
                                *has_children = true;
                            }
                        }
                        for _ in 0..open_tags.len() {
                            out.push_str("  ");
                        }
                        out.push_str(&escape_xml_text(text));
                        out.push('\n');
                    }
                }
            }
            _ => {}
        }

        if out.len() >= max_output_bytes {
            truncated = true;
            break;
        }
        offset = next;
    }

    if out == "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n" {
        return Err("未能从二进制 XML 中解析出有效标签。".into());
    }
    Ok((out, truncated))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn push_u16(buf: &mut Vec<u8>, v: u16) {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    fn push_u32(buf: &mut Vec<u8>, v: u32) {
        buf.extend_from_slice(&v.to_le_bytes());
    }

    fn build_string_pool_utf8(items: &[&str]) -> Vec<u8> {
        let mut str_bytes = Vec::new();
        let mut offsets = Vec::new();
        for &s in items {
            offsets.push(str_bytes.len() as u32);
            str_bytes.push(s.encode_utf16().count() as u8);
            str_bytes.push(s.len() as u8);
            str_bytes.extend_from_slice(s.as_bytes());
            str_bytes.push(0);
        }
        while str_bytes.len() % 4 != 0 {
            str_bytes.push(0);
        }
        let header_size = 28u16;
        let strings_start = header_size as u32 + (items.len() as u32) * 4;
        let chunk_size = strings_start + str_bytes.len() as u32;
        let mut chunk = Vec::new();
        push_u16(&mut chunk, RES_STRING_POOL_TYPE);
        push_u16(&mut chunk, header_size);
        push_u32(&mut chunk, chunk_size);
        push_u32(&mut chunk, items.len() as u32);
        push_u32(&mut chunk, 0);
        push_u32(&mut chunk, UTF8_FLAG);
        push_u32(&mut chunk, strings_start);
        push_u32(&mut chunk, 0);
        for off in offsets {
            push_u32(&mut chunk, off);
        }
        chunk.extend_from_slice(&str_bytes);
        chunk
    }

    fn build_ns_chunk(kind: u16, prefix: u32, uri: u32) -> Vec<u8> {
        let mut c = Vec::new();
        push_u16(&mut c, kind);
        push_u16(&mut c, 16);
        push_u32(&mut c, 24);
        push_u32(&mut c, 1);
        push_u32(&mut c, NO_ENTRY);
        push_u32(&mut c, prefix);
        push_u32(&mut c, uri);
        c
    }

    fn build_start_elem(ns: u32, name: u32, attrs: &[(u32, u32, u32, u8, u32)]) -> Vec<u8> {
        let mut c = Vec::new();
        let chunk_size = (16 + 20 + attrs.len() * 20) as u32;
        push_u16(&mut c, RES_XML_START_ELEMENT_TYPE);
        push_u16(&mut c, 16);
        push_u32(&mut c, chunk_size);
        push_u32(&mut c, 1);
        push_u32(&mut c, NO_ENTRY);
        push_u32(&mut c, ns);
        push_u32(&mut c, name);
        push_u16(&mut c, 20);
        push_u16(&mut c, 20);
        push_u16(&mut c, attrs.len() as u16);
        push_u16(&mut c, 0);
        push_u16(&mut c, 0);
        push_u16(&mut c, 0);
        for &(a_ns, a_name, a_raw, v_type, v_data) in attrs {
            push_u32(&mut c, a_ns);
            push_u32(&mut c, a_name);
            push_u32(&mut c, a_raw);
            push_u16(&mut c, 8);
            c.push(0);
            c.push(v_type);
            push_u32(&mut c, v_data);
        }
        c
    }

    fn build_end_elem(ns: u32, name: u32) -> Vec<u8> {
        let mut c = Vec::new();
        push_u16(&mut c, RES_XML_END_ELEMENT_TYPE);
        push_u16(&mut c, 16);
        push_u32(&mut c, 24);
        push_u32(&mut c, 1);
        push_u32(&mut c, NO_ENTRY);
        push_u32(&mut c, ns);
        push_u32(&mut c, name);
        c
    }

    pub(crate) fn sample_manifest_axml() -> Vec<u8> {
        // 0:android 1:uri 2:manifest 3:package 4:com.demo.app 5:versionCode 6:application 7:debuggable
        let pool = build_string_pool_utf8(&[
            "android",
            "http://schemas.android.com/apk/res/android",
            "manifest",
            "package",
            "com.demo.app",
            "versionCode",
            "application",
            "debuggable",
        ]);
        let mut body = Vec::new();
        body.extend_from_slice(&pool);
        body.extend_from_slice(&build_ns_chunk(RES_XML_START_NAMESPACE_TYPE, 0, 1));
        body.extend_from_slice(&build_start_elem(
            NO_ENTRY,
            2,
            &[
                (NO_ENTRY, 3, 4, 0x03, 4),
                (1, 5, NO_ENTRY, 0x10, 42),
            ],
        ));
        body.extend_from_slice(&build_start_elem(
            NO_ENTRY,
            6,
            &[(1, 7, NO_ENTRY, 0x12, 1)],
        ));
        body.extend_from_slice(&build_end_elem(NO_ENTRY, 6));
        body.extend_from_slice(&build_end_elem(NO_ENTRY, 2));
        body.extend_from_slice(&build_ns_chunk(RES_XML_END_NAMESPACE_TYPE, 0, 1));

        let mut doc = Vec::new();
        push_u16(&mut doc, RES_XML_TYPE);
        push_u16(&mut doc, 8);
        push_u32(&mut doc, (8 + body.len()) as u32);
        doc.extend_from_slice(&body);
        doc
    }

    #[test]
    fn decodes_manifest_axml_with_namespaces_strings_ints_and_booleans() {
        let doc = sample_manifest_axml();
        let (xml, truncated) = decode(&doc).unwrap();
        assert!(!truncated);
        assert!(xml.contains("xmlns:android=\"http://schemas.android.com/apk/res/android\""));
        assert!(xml.contains("package=\"com.demo.app\""));
        assert!(xml.contains("android:versionCode=\"42\""));
        assert!(xml.contains("<application android:debuggable=\"true\" />"));
        assert!(xml.contains("</manifest>"));
    }

    #[test]
    fn rejects_non_axml_payload() {
        assert!(decode(b"plain xml").is_err());
    }
}
