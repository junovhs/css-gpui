use std::{fs, path::Path};

use css_gpui::{ir::Typography, layout::TextMetrics};
use fontdb::{Database, Family, Query, Style, Weight};
use rustybuzz::{Face, UnicodeBuffer};

pub struct Fonts(Database);

impl Fonts {
    pub fn load(source: &Path, output: &Path) -> Self {
        let source = source.join("fonts");
        let destination = output.join("fonts");
        fs::create_dir_all(&destination).unwrap();
        println!("cargo:rerun-if-changed={}", source.display());
        let mut names: Vec<_> = fs::read_dir(&source)
            .expect("read the verified font assets")
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| name.ends_with(".ttf"))
            .collect();
        names.sort();

        let mut fonts = Database::new();
        let mut rust = String::from("const FONTS: &[&[u8]] = &[\n");
        for name in names {
            let file = source.join(&name);
            println!("cargo:rerun-if-changed={}", file.display());
            let bytes = fs::read(file).unwrap();
            fs::write(destination.join(&name), &bytes).unwrap();
            fonts.load_font_data(bytes);
            rust.push_str(&format!(
                "    include_bytes!({:?}),\n",
                format!("fonts/{name}")
            ));
        }
        rust.push_str("];\n");
        fs::write(output.join("fonts.rs"), rust).unwrap();
        Self(fonts)
    }

    pub fn measure(&self, typography: &Typography, italic: bool, text: &str) -> TextMetrics {
        let families: Vec<_> = typography
            .font_family
            .iter()
            .map(|name| Family::Name(name))
            .collect();
        let id = self
            .0
            .query(&Query {
                families: &families,
                weight: Weight(typography.font_weight),
                style: if italic { Style::Italic } else { Style::Normal },
                ..Query::default()
            })
            .expect("provide the authored fonts for text layout");
        self.0
            .with_face_data(id, |bytes, index| {
                let face = Face::from_slice(bytes, index).expect("parse authored font");
                let scale = typography.font_size / f32::from(face.units_per_em() as u16);
                let mut buffer = UnicodeBuffer::new();
                buffer.push_str(text);
                buffer.guess_segment_properties();
                let glyphs = rustybuzz::shape(&face, &[], buffer);
                // The pinned font is measured at the raster size of the fixture.
                // Use whole-pixel advances and extents for the hinted inline box.
                let advance = glyphs
                    .glyph_infos()
                    .iter()
                    .map(|glyph| {
                        let width = face
                            .glyph_hor_advance(rustybuzz::ttf_parser::GlyphId(
                                glyph.glyph_id as u16,
                            ))
                            .unwrap_or_default();
                        (f32::from(width) * scale).round()
                    })
                    .sum();
                TextMetrics {
                    advance,
                    ascent: (f32::from(face.ascender()) * scale).round(),
                    descent: (-f32::from(face.descender()) * scale).round(),
                }
            })
            .expect("read authored font")
    }
}
