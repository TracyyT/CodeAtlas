//! Deterministic synthetic repositories.
//!
//! The same size always produces the same bytes, so results from different
//! machines and versions describe the same work.

use std::fmt::Write;
use std::io;
use std::path::Path;

/// Files per generated repository.
pub const SIZES: [(&str, usize); 3] = [("small", 100), ("medium", 1_000), ("large", 5_000)];

const FILES_PER_DIRECTORY: usize = 20;
const FUNCTIONS_PER_FILE: usize = 8;

/// SplitMix64. Statistical quality hardly matters; stable output does.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit.max(1) as u64) as usize
    }
}

/// Writes a repository with `files` source files: 80% TypeScript, 20% Python.
///
/// Files import earlier files, mostly nearby ones, as layered code does. One
/// file in fifty also imports a later one, which creates cycles.
pub fn generate(root: &Path, files: usize) -> io::Result<()> {
    let mut random = Random(files as u64);
    std::fs::create_dir_all(root)?;
    std::fs::write(
        root.join("tsconfig.json"),
        r#"{"compilerOptions":{"baseUrl":".","paths":{"@/*":["web/*"]}}}"#,
    )?;
    let typescript = files * 4 / 5;
    for i in 0..typescript {
        write(
            root,
            &typescript_path(i),
            &typescript_file(i, typescript, &mut random),
        )?;
    }
    for i in 0..files - typescript {
        write(
            root,
            &format!("{}.py", python_module(i).replace('.', "/")),
            &python_file(i, &mut random),
        )?;
    }
    Ok(())
}

fn write(root: &Path, path: &str, text: &str) -> io::Result<()> {
    let path = root.join(path);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, text)
}

/// Path of the n-th TypeScript file, for benchmarks that edit one.
pub fn typescript_path(i: usize) -> String {
    format!("web/area{}/module{i}.ts", i / FILES_PER_DIRECTORY)
}

fn python_module(i: usize) -> String {
    format!("service.area{}.module{i}", i / FILES_PER_DIRECTORY)
}

/// Picks an earlier file, usually within the last forty.
fn earlier(i: usize, random: &mut Random) -> usize {
    if random.below(5) == 0 {
        random.below(i)
    } else {
        i - 1 - random.below(i.min(40))
    }
}

fn imports(i: usize, random: &mut Random) -> Vec<usize> {
    if i == 0 {
        return Vec::new();
    }
    let mut chosen: Vec<usize> = (0..1 + random.below(6))
        .map(|_| earlier(i, random))
        .collect();
    chosen.sort_unstable();
    chosen.dedup();
    chosen
}

fn typescript_file(i: usize, total: usize, random: &mut Random) -> String {
    let mut text = String::new();
    let mut targets = imports(i, random);
    if i % 50 == 49 && i + 1 < total {
        targets.push(i + 1);
    }
    for target in &targets {
        let module = format!("@/area{}/module{target}", target / FILES_PER_DIRECTORY);
        let _ = writeln!(
            text,
            "import {{ Service{target}, type Options{target}, compute{target}_0 }} from '{module}';"
        );
    }
    let _ = write!(
        text,
        "\nexport interface Options{i} {{ limit: number; label?: string }}\n\n\
         /** Coordinates step {i}. */\n\
         export class Service{i} {{\n  constructor(private options: Options{i}) {{}}\n\n  \
         run(input: number): number {{\n    let total = this.options.limit;\n"
    );
    for target in &targets {
        let _ = writeln!(
            text,
            "    if (input > {target}) {{ total += compute{target}_0(input); }}"
        );
    }
    let _ = write!(
        text,
        "    return this.finish(total);\n  }}\n\n  finish(value: number) {{ return compute{i}_0(value); }}\n}}\n"
    );
    for target in &targets {
        let _ = write!(
            text,
            "\nexport function build{target}From{i}(options: Options{target}) {{\n  \
             const service = new Service{target}(options);\n  return service.run({i});\n}}\n"
        );
    }
    for f in 0..FUNCTIONS_PER_FILE {
        let next = if f + 1 < FUNCTIONS_PER_FILE {
            format!("compute{i}_{}(value - 1)", f + 1)
        } else {
            "value".into()
        };
        let _ = write!(
            text,
            "\nexport function compute{i}_{f}(value: number): number {{\n  \
             for (let step = 0; step < value; step++) {{\n    \
             if (step % {} === 0 && value > {f}) {{ continue; }}\n    value -= step;\n  }}\n  \
             return value > 0 ? {next} : 0;\n}}\n",
            f + 2
        );
    }
    text
}

fn python_file(i: usize, random: &mut Random) -> String {
    let mut text = String::new();
    let targets = imports(i, random);
    for target in &targets {
        let _ = writeln!(
            text,
            "from {} import Worker{target}, step{target}_0",
            python_module(*target)
        );
    }
    let _ = write!(
        text,
        "\n\nclass Worker{i}:\n    \"\"\"Handles batch {i}.\"\"\"\n\n    \
         def __init__(self, size: int):\n        self.size = size\n\n    \
         def run(self, items):\n        total = 0\n        for item in items:\n            \
         if item and item > self.size:\n                total += step{i}_0(item)\n"
    );
    for target in &targets {
        let _ = writeln!(text, "        total += Worker{target}(total).run(items)");
    }
    text.push_str("        return total\n");
    for f in 0..FUNCTIONS_PER_FILE {
        let next = if f + 1 < FUNCTIONS_PER_FILE {
            format!("step{i}_{}(value)", f + 1)
        } else {
            "value".into()
        };
        let _ = write!(
            text,
            "\n\ndef step{i}_{f}(value):\n    if value > {f}:\n        return {next}\n    return 0\n"
        );
    }
    text
}
