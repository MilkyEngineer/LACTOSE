//! The surfaces `surface-dispatch` cooks into the engine's switch: one text of the module
//! `lactose.surface` for a number of surfaces, the shipped file with the body of
//! `surface_sample` replaced and nothing before it changed.
//!
//! Case zero and the default stay the standard surface. Each other case calls by name the one
//! method of a struct of its own that conforms to an interface, as `IMaterialSurface` of
//! `docs/proposals/artist-surfaces.md` would be, and each struct is three to six fragments of
//! arithmetic over what `SurfaceInput` holds: other code, not the same code with other
//! constants. They stand for a game's surfaces in number and in kind of work, and no engine
//! code draws one.

use std::collections::BTreeSet;
use std::fmt::Write as _;

/// The module's file below the shaders' directory: the one file a build changes.
pub(super) const MODULE: &str = "modules/lactose/surface.slang";

/// The function a build replaces, as the shipped module has it.
const SHIPPED: &str = "\
public SurfaceSample surface_sample(uint surface, SurfaceInput input)
{
    switch (surface)
    {
    case 0:
        return standard_surface(input);
    default:
        return standard_surface(input);
    }
}
";

/// The seed of every set. A set of any size is a prefix of every larger one, so two sets differ
/// by the surfaces the larger one adds.
const SEED: u64 = 0x5eed_0123_4567_89ab;

/// The salts there are: a salt is a multiple of 2^-24 from a half to one, so each is a 32-bit
/// float of its own and no two give one literal.
const SALTS: u32 = 1 << 23;

/// A kind of arithmetic a generated surface is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Fragment {
    /// A rim term, added to the emission.
    Rim,
    /// Value noise of two to four octaves over the base colour.
    Noise,
    /// A loop of one to eight turns, as many as the surface texture says.
    Turns,
    /// Two layers told apart by a mask, on either side of a branch.
    Layers,
    /// A palette through `pow` and `sin`.
    Palette,
    /// A blend toward the unperturbed normal by a height.
    Height,
    /// Bricks, each second row half a brick along.
    Brick,
    /// A roughness remapped by a smooth step.
    Remap,
}

impl Fragment {
    const ALL: [Self; 8] = [
        Self::Rim,
        Self::Noise,
        Self::Turns,
        Self::Layers,
        Self::Palette,
        Self::Height,
        Self::Brick,
        Self::Remap,
    ];

    /// Its statements over `sample` and `input`, one a line, `$` standing for a literal.
    const fn statements(self) -> &'static [&'static str] {
        match self {
            Self::Rim => &[
                "float rim = pow(saturate(1.0 - abs(dot(sample.normal, input.frame[2]))), 1.0 + $);",
                "sample.emissive += rim * float3($, $, $);",
            ],
            Self::Noise => &[
                "float3 at = (input.base.rgb + input.surface) * (2.0 + 20.0 * $);",
                "float sum = 0.0;",
                "float weight = 0.5;",
                "for (int octave = 0; octave < #; octave++)",
                "{",
                "    float3 cell = floor(at);",
                "    float3 part = at - cell;",
                "    part = part * part * (3.0 - 2.0 * part);",
                "    float low = frac(sin(dot(cell, float3(127.1, 311.7, 74.7))) * 43758.5);",
                "    float high = frac(sin(dot(cell + 1.0, float3(127.1, 311.7, 74.7))) * 43758.5);",
                "    sum += weight * lerp(low, high, (part.x + part.y + part.z) / 3.0);",
                "    at *= 1.5 + $;",
                "    weight *= 0.5;",
                "}",
                "sample.base_colour = saturate(sample.base_colour * ($ + sum));",
            ],
            Self::Turns => &[
                "int turns = 1 + int(saturate(input.surface.x) * 7.0);",
                "float2 spot = input.base.rg * (0.3 + $);",
                "for (int turn = 0; turn < turns; turn++)",
                "{",
                "    float2 square = float2(spot.x * spot.x - spot.y * spot.y, 2.0 * spot.x * spot.y);",
                "    spot = square * $ + input.base.gb;",
                "}",
                "sample.metallic = saturate(sample.metallic + $ * frac(dot(spot, spot)));",
            ],
            Self::Layers => &[
                "if (input.surface.x + input.base.b * $ > $ + 0.3)",
                "{",
                "    sample.base_colour *= float3($, $, $);",
                "    sample.metallic = 1.0 - sample.metallic;",
                "}",
                "else",
                "{",
                "    sample.base_colour = sqrt(sample.base_colour);",
                "    sample.roughness = saturate(sample.roughness * $ + input.surface.z);",
                "}",
            ],
            Self::Palette => &[
                "float3 phase = float3($, $, $) + dot(input.base.rgb, float3(0.299, 0.587, 0.114));",
                "float3 powered = pow(max(sample.base_colour, 0.001), float3(0.5 + 2.0 * $));",
                "sample.base_colour = powered * (0.5 + 0.5 * sin(6.2832 * phase));",
            ],
            Self::Height => &[
                "float height = saturate((input.surface.x - $) * (1.0 + 8.0 * $) + input.normal.z);",
                "float3 blended = lerp(sample.normal, input.frame[2], height);",
                "sample.normal = blended * rsqrt(max(dot(blended, blended), 0.0001));",
                "sample.occlusion = lerp(sample.occlusion, 1.0, height * $);",
            ],
            Self::Brick => &[
                "float2 wall = (input.base.rg + input.normal.xy) * float2(4.0 + 8.0 * $, 8.0 + 16.0 * $);",
                "wall.x += 0.5 * fmod(floor(wall.y), 2.0);",
                "float2 edge = abs(frac(wall) - 0.5);",
                "float mortar = step(0.4 + 0.08 * $, max(edge.x, edge.y));",
                "sample.base_colour = lerp(sample.base_colour, float3($), mortar);",
                "sample.occlusion *= 1.0 - $ * mortar;",
            ],
            Self::Remap => &[
                "float rough = smoothstep(0.3 * $, 0.6 + 0.4 * $, sample.roughness);",
                "sample.roughness = lerp(0.3 * $, 0.5 + 0.5 * $, rough * rough);",
            ],
        }
    }

    /// Its text in a block of its own, each `$` a literal of `random`'s from 0.05 to 0.95 and
    /// `#` a count from two to four.
    fn write(self, random: &mut Random, text: &mut String) {
        text.push_str("        {\n");
        for statement in self.statements() {
            text.push_str("            ");
            for c in statement.chars() {
                let _ = match c {
                    '$' => write!(text, "0.{:03}", 50 + random.below(901)),
                    '#' => write!(text, "{}", 2 + random.below(3)),
                    c => write!(text, "{c}"),
                };
            }
            text.push('\n');
        }
        text.push_str("        }\n");
    }
}

/// A generated surface: its fragments in their order, and their text as the body of its method.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Surface {
    fragments: Vec<Fragment>,
    body: String,
}

/// The surfaces of cases 1 to `count - 1`, in case order.
fn generated(count: u32) -> Vec<Surface> {
    let mut random = Random(SEED);
    let mut seen = BTreeSet::new();
    let mut surfaces = Vec::new();
    while surfaces.len() + 1 < count as usize {
        // Three to six kinds of the eight, each once, in an order of their own.
        let mut kinds = Fragment::ALL.to_vec();
        let fragments: Vec<Fragment> = (0..3 + random.below(4))
            .map(|_| kinds.remove(random.below(kinds.len() as u32) as usize))
            .collect();
        if !seen.insert(fragments.clone()) {
            continue;
        }
        let mut body = String::new();
        for fragment in &fragments {
            fragment.write(&mut random, &mut body);
        }
        surfaces.push(Surface { fragments, body });
    }
    surfaces
}

/// The module's text for `surfaces` surfaces, the standard one among them, from the `shipped`
/// one. With a `salt` every case, case zero and the default too, scales its occlusion by a
/// literal no other salt gives, so that each stage that holds the switch is code no driver has
/// compiled before.
///
/// # Errors
///
/// The shipped text does not hold [`SHIPPED`] exactly once, or no surface is asked for.
pub(super) fn module(shipped: &str, surfaces: u32, salt: Option<u32>) -> Result<String, String> {
    if surfaces == 0 {
        return Err("a switch of no surface".to_owned());
    }
    let found = shipped.matches(SHIPPED).count();
    if found != 1 {
        return Err(format!(
            "{MODULE} holds the switch this build replaces {found} times, and not once"
        ));
    }
    let returned = |case: u32, value: &str| match salt {
        None => format!("        return {value};\n"),
        Some(salt) => format!("        return salted({value}, {});\n", salt_literal(salt, case)),
    };
    let standard = returned(0, "standard_surface(input)");
    let mut text = format!(
        "public SurfaceSample surface_sample(uint surface, SurfaceInput input)\n{{\n    switch \
         (surface)\n    {{\n    case 0:\n{standard}"
    );
    for case in 1..surfaces {
        let _ = write!(
            text,
            "    case {case}:\n    {{\n        Surface{case} cooked;\n{}    }}\n",
            returned(case, "cooked.evaluate(input)")
        );
    }
    let _ = write!(text, "    default:\n{standard}    }}\n}}\n");
    if salt.is_some() {
        text.push_str(
            "\nSurfaceSample salted(SurfaceSample sample, float salt)\n{\n    sample.occlusion *= \
             salt;\n    return sample;\n}\n",
        );
    }
    if surfaces > 1 {
        text.push_str(
            "\ninterface IMaterialSurface\n{\n    SurfaceSample evaluate(SurfaceInput input);\n\
             };\n",
        );
    }
    for (surface, case) in generated(surfaces).iter().zip(1..) {
        let _ = write!(
            text,
            "\nstruct Surface{case} : IMaterialSurface\n{{\n    SurfaceSample \
             evaluate(SurfaceInput input)\n    {{\n        SurfaceSample sample = \
             standard_surface(input);\n        float alpha = sample.alpha;\n{}        \
             sample.alpha = alpha;\n        return sample;\n    }}\n}};\n",
            surface.body
        );
    }
    Ok(shipped.replacen(SHIPPED, &text, 1))
}

/// The literal `salt` scales `case` by.
fn salt_literal(salt: u32, case: u32) -> String {
    let value = SALTS + salt.wrapping_add(case) % SALTS;
    format!("{:?}", f64::from(value) / f64::from(2 * SALTS))
}

/// The sets' own sequence of numbers (SplitMix64), the same on every host.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A number under `bound`.
    fn below(&mut self, bound: u32) -> u32 {
        (self.next() % u64::from(bound)) as u32
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn shipped() -> String {
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shaders").join(MODULE);
        std::fs::read_to_string(file).unwrap()
    }

    #[test]
    fn each_surface_is_three_to_six_fragments_in_a_sequence_of_its_own() {
        let set = generated(128);
        assert_eq!(set.len(), 127);
        let sequences: BTreeSet<_> = set.iter().map(|surface| &surface.fragments).collect();
        assert_eq!(sequences.len(), set.len(), "two surfaces have one sequence");
        for Surface { fragments, .. } in &set {
            assert!((3..=6).contains(&fragments.len()), "{fragments:?}");
        }
        for kind in Fragment::ALL {
            assert!(set.iter().any(|surface| surface.fragments.contains(&kind)), "{kind:?}");
        }
    }

    #[test]
    fn a_set_is_the_first_of_every_larger_one() {
        let largest = generated(128);
        for count in [1, 16, 64] {
            assert_eq!(generated(count), largest[..count as usize - 1], "{count}");
        }
    }

    /// Over the shipped file: one surface with no salt is that file, and every other build
    /// keeps its text up to the switch.
    #[test]
    fn a_build_keeps_the_shipped_text_before_the_switch() {
        let shipped = shipped();
        let before = shipped.find(SHIPPED).expect("the shipped switch");
        assert_eq!(module(&shipped, 1, None).unwrap(), shipped);
        for (surfaces, salt) in [(1, Some(7)), (16, None), (64, Some(7)), (128, None)] {
            let built = module(&shipped, surfaces, salt).unwrap();
            assert_eq!(built[..before], shipped[..before], "{surfaces}, {salt:?}");
            let cases = built.lines().filter(|line| line.starts_with("    case ")).count();
            assert_eq!(cases as u32, surfaces);
            assert_eq!(built.matches(" : IMaterialSurface\n").count() as u32, surfaces - 1);
            assert_eq!(built.matches("public SurfaceSample surface_sample(").count(), 1);
            assert!(!built.contains(['$', '#']), "{surfaces}: a literal not written");
        }
    }

    #[test]
    fn the_switch_is_replaced_exactly_once_or_no_build_is_made() {
        let shipped = shipped();
        let gone = shipped.replace("    case 0:\n", "    case 0u:\n");
        assert!(module(&gone, 16, None).unwrap_err().contains(" 0 times"));
        let twice = format!("{shipped}{SHIPPED}");
        assert!(module(&twice, 16, None).unwrap_err().contains(" 2 times"));
        assert!(module(&shipped, 0, None).is_err());
    }

    /// Every case holds the salt, no two salts give one literal, and an unsalted build has none.
    #[test]
    fn a_salt_is_in_every_case_and_is_no_other_salt_s() {
        let shipped = shipped();
        let literals = |salt| -> BTreeSet<String> {
            let text = module(&shipped, 16, Some(salt)).unwrap();
            let salted = text.lines().filter(|line| line.starts_with("        return salted("));
            let literals: Vec<_> =
                salted.map(|line| line.rsplit(", ").next().unwrap().to_owned()).collect();
            assert_eq!(literals.len(), 17, "sixteen cases and the default");
            literals.into_iter().collect()
        };
        assert_eq!(literals(1).len(), 16);
        assert!(literals(1).is_disjoint(&literals(1_000)));
        assert!(!module(&shipped, 16, None).unwrap().contains("salted"));
        for salt in [0, 1, SALTS - 1, u32::MAX] {
            let value: f64 = salt_literal(salt, 0).parse().unwrap();
            assert!((0.5..1.0).contains(&value), "{salt}: {value}");
            assert_eq!(f64::from(value as f32), value, "{salt}: exact in 32 bits");
        }
        assert_ne!(salt_literal(SALTS - 1, 0), salt_literal(SALTS - 2, 0));
    }
}
