//! `param.sfo` do PS5: o que o menu de carregar do console mostra de cada save.
//! Só dois campos mudam; qualquer coisa fora do formato conhecido é recusada.

use std::ops::Range;

const MAGIC: &[u8] = b"\0PSF";
const HEADER_LEN: usize = 20;
const ENTRY_LEN: usize = 16;
const MAX_ENTRIES: usize = 256;

const FMT_UTF8: u16 = 0x0204;
const FMT_INT32: u16 = 0x0404;

const KEY_SUBTITLE: &[u8] = b"SUBTITLE";
const KEY_LIST_PARAM: &[u8] = b"SAVEDATA_LIST_PARAM";
const LIST_PARAM_LEN: usize = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuInfo {
    pub title: String,
    pub list_param: [u8; 4],
}

struct EntryMeta {
    index: usize,
    entry_offset: usize,
    data_len: usize,
    data_max_len: usize,
    data_range: Range<usize>,
}

struct ParsedSfo {
    subtitle: EntryMeta,
    list_param: EntryMeta,
}

pub fn read_menu(sfo: &[u8]) -> Option<MenuInfo> {
    let parsed = parse_sfo(sfo)?;

    let subtitle_slot = sfo.get(parsed.subtitle.data_range)?;
    let used = subtitle_slot.get(..parsed.subtitle.data_len)?;
    // Formato 0x0204 exige terminador NUL no fim do tamanho usado.
    if used.last() != Some(&0) {
        return None;
    }
    let nul_pos = used.iter().position(|&b| b == 0)?;
    let title = std::str::from_utf8(used.get(..nul_pos)?).ok()?.to_owned();

    let list_param_bytes = sfo.get(parsed.list_param.data_range)?;
    let list_param: [u8; LIST_PARAM_LEN] = list_param_bytes.try_into().ok()?;

    Some(MenuInfo { title, list_param })
}

pub fn write_menu(sfo: &[u8], menu: &MenuInfo) -> Option<Vec<u8>> {
    let parsed = parse_sfo(sfo)?;

    // Corta no primeiro NUL embutido e respeita fronteira UTF-8 reservando 1 byte para o NUL.
    let before_nul = menu.title.split('\0').next().unwrap_or("");
    let max_text_bytes = parsed.subtitle.data_max_len.checked_sub(1)?;
    let truncated = truncate_utf8(before_nul, max_text_bytes);
    let new_subtitle_len = u32::try_from(truncated.len().checked_add(1)?).ok()?;

    let mut out = sfo.to_vec();

    let subtitle_slot = out.get_mut(parsed.subtitle.data_range)?;
    subtitle_slot.fill(0);
    subtitle_slot
        .get_mut(..truncated.len())?
        .copy_from_slice(truncated.as_bytes());

    let len_offset = parsed.subtitle.entry_offset.checked_add(4)?;
    let len_end = len_offset.checked_add(4)?;
    out.get_mut(len_offset..len_end)?
        .copy_from_slice(&new_subtitle_len.to_le_bytes());

    out.get_mut(parsed.list_param.data_range)?
        .copy_from_slice(&menu.list_param);

    Some(out)
}

fn parse_sfo(sfo: &[u8]) -> Option<ParsedSfo> {
    if sfo.get(..4)? != MAGIC {
        return None;
    }

    let key_table_start = usize::try_from(read_u32_le(sfo, 8)?).ok()?;
    let data_table_start = usize::try_from(read_u32_le(sfo, 12)?).ok()?;
    let entry_count = usize::try_from(read_u32_le(sfo, 16)?).ok()?;

    if entry_count > MAX_ENTRIES {
        return None;
    }

    let entries_len = entry_count.checked_mul(ENTRY_LEN)?;
    let index_table_end = HEADER_LEN.checked_add(entries_len)?;
    let entries_bytes = sfo.get(HEADER_LEN..index_table_end)?;
    let (entries, remainder) = entries_bytes.as_chunks::<ENTRY_LEN>();
    if !remainder.is_empty() {
        return None;
    }

    if !(index_table_end..=sfo.len()).contains(&key_table_start) {
        return None;
    }
    if !(index_table_end..=sfo.len()).contains(&data_table_start) {
        return None;
    }

    let mut key_table_end = key_table_start;
    let mut all_data_ranges = Vec::with_capacity(entry_count);
    let mut subtitle: Option<EntryMeta> = None;
    let mut list_param: Option<EntryMeta> = None;

    for (index, raw_entry) in entries.iter().enumerate() {
        let entry_offset = HEADER_LEN.checked_add(index.checked_mul(ENTRY_LEN)?)?;
        let key_offset = usize::from(read_u16_le(raw_entry, 0)?);
        let data_fmt = read_u16_le(raw_entry, 2)?;
        let data_len = usize::try_from(read_u32_le(raw_entry, 4)?).ok()?;
        let data_max_len = usize::try_from(read_u32_le(raw_entry, 8)?).ok()?;
        let data_offset = usize::try_from(read_u32_le(raw_entry, 12)?).ok()?;

        let key_start = key_table_start.checked_add(key_offset)?;
        let key_tail = sfo.get(key_start..)?;
        let key_len = key_tail.iter().position(|&b| b == 0)?;
        let key_end = key_start.checked_add(key_len)?.checked_add(1)?;
        let key_bytes = key_tail.get(..key_len)?;
        key_table_end = key_table_end.max(key_end);

        if data_max_len == 0 || data_len > data_max_len {
            return None;
        }

        let data_start = data_table_start.checked_add(data_offset)?;
        let data_end = data_start.checked_add(data_max_len)?;
        if data_end > sfo.len() {
            return None;
        }

        let data_range = data_start..data_end;
        all_data_ranges.push((index, data_range.clone()));

        if key_bytes == KEY_SUBTITLE {
            if subtitle.is_some() || data_fmt != FMT_UTF8 || data_len == 0 {
                return None;
            }
            subtitle = Some(EntryMeta {
                index,
                entry_offset,
                data_len,
                data_max_len,
                data_range,
            });
        } else if key_bytes == KEY_LIST_PARAM {
            if list_param.is_some()
                || data_fmt != FMT_INT32
                || data_len != LIST_PARAM_LEN
                || data_max_len != LIST_PARAM_LEN
            {
                return None;
            }
            list_param = Some(EntryMeta {
                index,
                entry_offset,
                data_len,
                data_max_len,
                data_range,
            });
        }
    }

    let subtitle = subtitle?;
    let list_param = list_param?;

    let header_range = 0..index_table_end;
    let key_range = key_table_start..key_table_end;

    // Garante que nenhum dado invada o cabecalho, o indice ou a tabela de chaves.
    for (_, range) in &all_data_ranges {
        if ranges_overlap(range, &header_range) || ranges_overlap(range, &key_range) {
            return None;
        }
    }

    // Garante que os campos editaveis nao se sobreponham entre si nem a outras entradas.
    for target in [&subtitle, &list_param] {
        for (other_idx, other_range) in &all_data_ranges {
            if *other_idx != target.index && ranges_overlap(&target.data_range, other_range) {
                return None;
            }
        }
    }

    Some(ParsedSfo {
        subtitle,
        list_param,
    })
}

fn read_u16_le(buf: &[u8], offset: usize) -> Option<u16> {
    let end = offset.checked_add(2)?;
    let bytes: [u8; 2] = buf.get(offset..end)?.try_into().ok()?;
    Some(u16::from_le_bytes(bytes))
}

fn read_u32_le(buf: &[u8], offset: usize) -> Option<u32> {
    let end = offset.checked_add(4)?;
    let bytes: [u8; 4] = buf.get(offset..end)?.try_into().ok()?;
    Some(u32::from_le_bytes(bytes))
}

fn ranges_overlap(a: &Range<usize>, b: &Range<usize>) -> bool {
    a.start < b.end && b.start < a.end
}

fn truncate_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s.get(..end).unwrap_or("")
}

#[cfg(test)]
pub(crate) mod fixtures {
    pub fn fake_sfo(title: &str, list_param: [u8; 4]) -> Vec<u8> {
        super::tests::sample_sfo(title, 128, list_param)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct EntrySpec<'a> {
        key: &'a str,
        fmt: u16,
        data: Vec<u8>,
        max_len: usize,
    }

    fn utf8_entry<'a>(key: &'a str, text: &str, max_len: usize) -> EntrySpec<'a> {
        let mut data = text.as_bytes().to_vec();
        data.push(0);
        EntrySpec {
            key,
            fmt: FMT_UTF8,
            data,
            max_len,
        }
    }

    fn int32_entry(key: &str, value: [u8; 4]) -> EntrySpec<'_> {
        EntrySpec {
            key,
            fmt: FMT_INT32,
            data: value.to_vec(),
            max_len: 4,
        }
    }

    fn align4(n: usize) -> usize {
        (n + 3) & !3
    }

    fn build_sfo(specs: &[EntrySpec<'_>]) -> Vec<u8> {
        let mut key_table = Vec::new();
        let mut key_offsets = Vec::with_capacity(specs.len());
        for spec in specs {
            key_offsets.push(u16::try_from(key_table.len()).unwrap());
            key_table.extend_from_slice(spec.key.as_bytes());
            key_table.push(0);
        }
        key_table.resize(align4(key_table.len()), 0);

        let mut data_table = Vec::new();
        let mut data_offsets = Vec::with_capacity(specs.len());
        for spec in specs {
            data_offsets.push(u32::try_from(data_table.len()).unwrap());
            let mut slot = vec![0u8; spec.max_len];
            let copy_len = spec.data.len().min(spec.max_len);
            slot[..copy_len].copy_from_slice(&spec.data[..copy_len]);
            data_table.extend_from_slice(&slot);
            data_table.resize(align4(data_table.len()), 0);
        }

        let key_table_start = HEADER_LEN + specs.len() * ENTRY_LEN;
        let data_table_start = key_table_start + key_table.len();

        let mut out = Vec::with_capacity(data_table_start + data_table.len());
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&0x0000_0101u32.to_le_bytes());
        out.extend_from_slice(&u32::try_from(key_table_start).unwrap().to_le_bytes());
        out.extend_from_slice(&u32::try_from(data_table_start).unwrap().to_le_bytes());
        out.extend_from_slice(&u32::try_from(specs.len()).unwrap().to_le_bytes());

        for (i, spec) in specs.iter().enumerate() {
            out.extend_from_slice(&key_offsets[i].to_le_bytes());
            out.extend_from_slice(&spec.fmt.to_le_bytes());
            out.extend_from_slice(&u32::try_from(spec.data.len()).unwrap().to_le_bytes());
            out.extend_from_slice(&u32::try_from(spec.max_len).unwrap().to_le_bytes());
            out.extend_from_slice(&data_offsets[i].to_le_bytes());
        }

        out.extend_from_slice(&key_table);
        out.extend_from_slice(&data_table);
        out
    }

    pub(super) fn sample_sfo(subtitle: &str, subtitle_max: usize, list_param: [u8; 4]) -> Vec<u8> {
        build_sfo(&[
            utf8_entry("CATEGORY", "sd", 4),
            EntrySpec {
                key: "PARAMS",
                fmt: 0x0004,
                data: vec![0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF, 0x11, 0x22],
                max_len: 8,
            },
            int32_entry("SAVEDATA_LIST_PARAM", list_param),
            utf8_entry("SUBTITLE", subtitle, subtitle_max),
            utf8_entry("TITLE_ID", "PPSA00001", 12),
        ])
    }

    fn patch_u32(buf: &mut [u8], offset: usize, value: u32) {
        buf[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn patch_u16(buf: &mut [u8], offset: usize, value: u16) {
        buf[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    #[test]
    fn reads_writes_and_rereads_menu_info() {
        let sfo = sample_sfo("Capitulo 1 - 12%", 32, [12, 0, 0, 0]);
        let initial = read_menu(&sfo).expect("deveria ler sfo valido");
        assert_eq!(
            initial,
            MenuInfo {
                title: "Capitulo 1 - 12%".to_owned(),
                list_param: [12, 0, 0, 0],
            }
        );

        let updated_menu = MenuInfo {
            title: "Final - 100%".to_owned(),
            list_param: [100, 1, 2, 3],
        };
        let written = write_menu(&sfo, &updated_menu).expect("deveria gravar sfo valido");
        assert_eq!(written.len(), sfo.len());
        assert_eq!(read_menu(&written), Some(updated_menu));
    }

    #[test]
    fn overwrites_long_title_with_short_title_and_zeroes_remainder() {
        let sfo = sample_sfo("Titulo Bem Longo Para Sobrar", 32, [1, 2, 3, 4]);
        let parsed = parse_sfo(&sfo).expect("sfo valido");

        let short = MenuInfo {
            title: "OK".to_owned(),
            list_param: [9, 8, 7, 6],
        };
        let written = write_menu(&sfo, &short).expect("deveria gravar titulo curto");

        assert_eq!(read_menu(&written), Some(short));

        // Confirma que nenhum byte antigo sobrou apos o NUL no slot de SUBTITLE.
        let slot = &written[parsed.subtitle.data_range];
        assert_eq!(&slot[..3], b"OK\0");
        assert!(slot[3..].iter().all(|&b| b == 0));

        // Confirma que o tamanho usado no indice foi atualizado para bytes + NUL.
        let used_len = read_u32_le(&written, parsed.subtitle.entry_offset + 4).unwrap();
        assert_eq!(used_len, 3);
    }

    #[test]
    fn truncates_accented_utf8_title_on_char_boundary() {
        // Maximo 5 permite 4 bytes de texto + NUL; "Caf" (3) cabe, "é" (2) nao cabe inteiro.
        let sfo = sample_sfo("A", 5, [0, 0, 0, 0]);
        let parsed = parse_sfo(&sfo).unwrap();
        let written = write_menu(
            &sfo,
            &MenuInfo {
                title: "Café!".to_owned(),
                list_param: [50, 0, 0, 0],
            },
        )
        .expect("deveria truncar em fronteira UTF-8");

        let reread = read_menu(&written).expect("deveria reler apos corte");
        assert_eq!(reread.title, "Caf");
        assert_eq!(&written[parsed.subtitle.data_range], b"Caf\0\0");
        assert_eq!(
            read_u32_le(&written, parsed.subtitle.entry_offset + 4),
            Some(4)
        );

        // Maximo 6 permite 5 bytes de texto + NUL; "Café" tem exatamente 5 bytes em UTF-8.
        let sfo_exact = sample_sfo("A", 6, [0, 0, 0, 0]);
        let written_exact = write_menu(
            &sfo_exact,
            &MenuInfo {
                title: "Café!".to_owned(),
                list_param: [50, 0, 0, 0],
            },
        )
        .expect("deveria caber com acento completo");
        assert_eq!(read_menu(&written_exact).unwrap().title, "Café");

        // Maximo 1 comporta apenas o terminador NUL.
        let sfo_min = sample_sfo("", 1, [0, 0, 0, 0]);
        let written_min = write_menu(
            &sfo_min,
            &MenuInfo {
                title: "Á".to_owned(),
                list_param: [0, 0, 0, 0],
            },
        )
        .expect("deveria aceitar slot de 1 byte");
        assert_eq!(read_menu(&written_min).unwrap().title, "");
    }

    #[test]
    fn cuts_title_at_embedded_nul() {
        let sfo = sample_sfo("Inicial", 24, [0, 0, 0, 0]);
        let parsed = parse_sfo(&sfo).unwrap();

        let written = write_menu(
            &sfo,
            &MenuInfo {
                title: "Vice\0City".to_owned(),
                list_param: [7, 0, 0, 0],
            },
        )
        .expect("deveria cortar no NUL embutido");

        let reread = read_menu(&written).unwrap();
        assert_eq!(reread.title, "Vice");
        assert_eq!(
            read_u32_le(&written, parsed.subtitle.entry_offset + 4),
            Some(5)
        );
        assert!(
            written[parsed.subtitle.data_range][4..]
                .iter()
                .all(|&b| b == 0)
        );
    }

    #[test]
    fn preserves_all_other_bytes_when_writing() {
        let sfo = sample_sfo("Original", 24, [1, 2, 3, 4]);
        let parsed = parse_sfo(&sfo).unwrap();

        let written = write_menu(
            &sfo,
            &MenuInfo {
                title: "Novo".to_owned(),
                list_param: [99, 88, 77, 66],
            },
        )
        .unwrap();

        assert_eq!(written.len(), sfo.len());

        let subtitle_len_range = parsed.subtitle.entry_offset + 4..parsed.subtitle.entry_offset + 8;

        for idx in 0..sfo.len() {
            let allowed = subtitle_len_range.contains(&idx)
                || parsed.subtitle.data_range.contains(&idx)
                || parsed.list_param.data_range.contains(&idx);
            if !allowed {
                assert_eq!(written[idx], sfo[idx], "byte inesperado alterado em {idx}");
            }
        }
    }

    #[test]
    fn rejects_all_truncated_prefixes_without_panicking() {
        let sfo = sample_sfo("Save 1", 16, [10, 20, 30, 40]);
        let menu = MenuInfo {
            title: "Teste".to_owned(),
            list_param: [1, 2, 3, 4],
        };

        for len in 0..sfo.len() {
            let prefix = &sfo[..len];
            assert_eq!(
                read_menu(prefix),
                None,
                "prefixo de tamanho {len} deveria falhar"
            );
            assert_eq!(
                write_menu(prefix, &menu),
                None,
                "escrita em prefixo {len} deveria falhar"
            );
        }
    }

    #[test]
    fn rejects_lying_sizes_and_offsets_without_panicking() {
        let base = sample_sfo("Save", 16, [1, 2, 3, 4]);
        let parsed = parse_sfo(&base).unwrap();
        let menu = MenuInfo {
            title: "Novo".to_owned(),
            list_param: [0; 4],
        };

        // key_table_start fora do arquivo e overflow.
        let mut bad_key_start = base.clone();
        patch_u32(&mut bad_key_start, 8, u32::MAX);
        assert_eq!(read_menu(&bad_key_start), None);
        assert_eq!(write_menu(&bad_key_start, &menu), None);

        // data_table_start fora do arquivo e overflow.
        let mut bad_data_start = base.clone();
        patch_u32(&mut bad_data_start, 12, u32::MAX);
        assert_eq!(read_menu(&bad_data_start), None);
        assert_eq!(write_menu(&bad_data_start, &menu), None);

        // entry_count absurdo e acima do limite de 256.
        let mut bad_count_max = base.clone();
        patch_u32(&mut bad_count_max, 16, u32::MAX);
        assert_eq!(read_menu(&bad_count_max), None);

        let mut bad_count_257 = base.clone();
        patch_u32(&mut bad_count_257, 16, 257);
        assert_eq!(read_menu(&bad_count_257), None);

        // data_offset com overflow em checked_add.
        let mut bad_data_offset = base.clone();
        patch_u32(
            &mut bad_data_offset,
            parsed.subtitle.entry_offset + 12,
            u32::MAX,
        );
        assert_eq!(read_menu(&bad_data_offset), None);

        // data_max_len com overflow em checked_add.
        let mut bad_max_len = base.clone();
        patch_u32(&mut bad_max_len, parsed.subtitle.entry_offset + 8, u32::MAX);
        assert_eq!(read_menu(&bad_max_len), None);

        // key_offset fora do arquivo.
        let mut bad_key_offset = base.clone();
        patch_u16(&mut bad_key_offset, parsed.subtitle.entry_offset, u16::MAX);
        assert_eq!(read_menu(&bad_key_offset), None);

        // Chave sem terminador NUL ate o fim do arquivo.
        let mut unterminated_key = base.clone();
        let key_table_start = read_u32_le(&unterminated_key, 8).unwrap() as usize;
        for b in &mut unterminated_key[key_table_start..] {
            if *b == 0 {
                *b = b'X';
            }
        }
        assert_eq!(read_menu(&unterminated_key), None);
    }

    #[test]
    fn rejects_wrong_magic() {
        let mut sfo = sample_sfo("Save", 16, [1, 2, 3, 4]);
        sfo[3] = b'X';
        let menu = MenuInfo {
            title: "Novo".to_owned(),
            list_param: [0; 4],
        };
        assert_eq!(read_menu(&sfo), None);
        assert_eq!(write_menu(&sfo, &menu), None);
    }

    #[test]
    fn rejects_missing_required_fields() {
        let without_subtitle = build_sfo(&[int32_entry("SAVEDATA_LIST_PARAM", [1, 2, 3, 4])]);
        assert_eq!(read_menu(&without_subtitle), None);

        let without_list_param = build_sfo(&[utf8_entry("SUBTITLE", "Save", 16)]);
        assert_eq!(read_menu(&without_list_param), None);
    }

    #[test]
    fn rejects_duplicate_required_fields() {
        let dup_subtitle = build_sfo(&[
            int32_entry("SAVEDATA_LIST_PARAM", [1, 2, 3, 4]),
            utf8_entry("SUBTITLE", "Um", 8),
            utf8_entry("SUBTITLE", "Dois", 8),
        ]);
        assert_eq!(read_menu(&dup_subtitle), None);

        let dup_list_param = build_sfo(&[
            int32_entry("SAVEDATA_LIST_PARAM", [1, 2, 3, 4]),
            int32_entry("SAVEDATA_LIST_PARAM", [5, 6, 7, 8]),
            utf8_entry("SUBTITLE", "Um", 8),
        ]);
        assert_eq!(read_menu(&dup_list_param), None);
    }

    #[test]
    fn rejects_invalid_format_or_size() {
        let base = sample_sfo("Save", 16, [1, 2, 3, 4]);
        let parsed = parse_sfo(&base).unwrap();

        // Formato errado em SUBTITLE.
        let mut bad_sub_fmt = base.clone();
        patch_u16(
            &mut bad_sub_fmt,
            parsed.subtitle.entry_offset + 2,
            FMT_INT32,
        );
        assert_eq!(read_menu(&bad_sub_fmt), None);

        // Formato errado em SAVEDATA_LIST_PARAM.
        let mut bad_param_fmt = base.clone();
        patch_u16(
            &mut bad_param_fmt,
            parsed.list_param.entry_offset + 2,
            FMT_UTF8,
        );
        assert_eq!(read_menu(&bad_param_fmt), None);

        // Tamanho diferente de 4 em SAVEDATA_LIST_PARAM.
        let mut bad_param_len = base.clone();
        patch_u32(&mut bad_param_len, parsed.list_param.entry_offset + 4, 2);
        assert_eq!(read_menu(&bad_param_len), None);

        let mut bad_param_max = base.clone();
        patch_u32(&mut bad_param_max, parsed.list_param.entry_offset + 8, 8);
        assert_eq!(read_menu(&bad_param_max), None);

        // Maximo 0 em SUBTITLE.
        let mut zero_max = base.clone();
        patch_u32(&mut zero_max, parsed.subtitle.entry_offset + 4, 0);
        patch_u32(&mut zero_max, parsed.subtitle.entry_offset + 8, 0);
        assert_eq!(read_menu(&zero_max), None);

        // Tamanho usado maior que o maximo.
        let mut used_gt_max = base.clone();
        patch_u32(&mut used_gt_max, parsed.subtitle.entry_offset + 4, 17);
        assert_eq!(read_menu(&used_gt_max), None);

        // SUBTITLE com tamanho usado 0.
        let mut zero_used = base.clone();
        patch_u32(&mut zero_used, parsed.subtitle.entry_offset + 4, 0);
        assert_eq!(read_menu(&zero_used), None);

        // SUBTITLE sem terminador NUL no fim do tamanho usado.
        let mut no_nul = base.clone();
        let last_used = parsed.subtitle.data_range.start + parsed.subtitle.data_len - 1;
        no_nul[last_used] = b'!';
        assert_eq!(read_menu(&no_nul), None);

        // SUBTITLE com UTF-8 invalido.
        let mut bad_utf8 = base.clone();
        bad_utf8[parsed.subtitle.data_range.start] = 0xFF;
        assert_eq!(read_menu(&bad_utf8), None);
    }

    #[test]
    fn rejects_overlapping_fields_and_tables() {
        let base = sample_sfo("Save", 16, [1, 2, 3, 4]);
        let parsed = parse_sfo(&base).unwrap();

        // SUBTITLE sobrepondo SAVEDATA_LIST_PARAM.
        let mut sub_over_param = base.clone();
        let param_rel = read_u32_le(&base, parsed.list_param.entry_offset + 12).unwrap();
        patch_u32(
            &mut sub_over_param,
            parsed.subtitle.entry_offset + 12,
            param_rel,
        );
        assert_eq!(read_menu(&sub_over_param), None);

        // SUBTITLE sobrepondo dado de outra entrada (PARAMS, indice 1).
        let mut sub_over_other = base.clone();
        let params_rel = read_u32_le(&base, HEADER_LEN + ENTRY_LEN + 12).unwrap();
        patch_u32(
            &mut sub_over_other,
            parsed.subtitle.entry_offset + 12,
            params_rel + 4,
        );
        assert_eq!(read_menu(&sub_over_other), None);

        // SAVEDATA_LIST_PARAM sobrepondo dado de outra entrada (CATEGORY, indice 0).
        let mut param_over_other = base.clone();
        let category_rel = read_u32_le(&base, HEADER_LEN + 12).unwrap();
        patch_u32(
            &mut param_over_other,
            parsed.list_param.entry_offset + 12,
            category_rel,
        );
        assert_eq!(read_menu(&param_over_other), None);

        // Tabela de chaves invadindo o cabecalho/indice.
        let mut key_over_index = base.clone();
        patch_u32(&mut key_over_index, 8, HEADER_LEN as u32);
        assert_eq!(read_menu(&key_over_index), None);

        // Tabela de dados invadindo o cabecalho/indice.
        let mut data_over_index = base.clone();
        patch_u32(&mut data_over_index, 12, HEADER_LEN as u32);
        assert_eq!(read_menu(&data_over_index), None);

        // Tabela de dados invadindo a tabela de chaves.
        let mut data_over_keys = base.clone();
        let key_start = read_u32_le(&base, 8).unwrap();
        patch_u32(&mut data_over_keys, 12, key_start);
        assert_eq!(read_menu(&data_over_keys), None);
    }
}
