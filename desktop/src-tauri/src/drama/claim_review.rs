//! 在可核实的改编中提示原文未支持的结果量或绝对化结论。不能据此判假、改写或拒收。
use regex::Regex;
use std::sync::LazyLock;

static MEASURE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?ix)(?P<n>\d+(?:\.\d+)?|[零一二三四五六七八九十百两]+|\b(?:one|two|three|four|five|six|seven|eight|nine|ten))\s*
    (?P<u>毫米|厘米|千米|米|千克|公斤|毫克|克|毫升|升|倍|%|％|(?:millimet(?:er|re)s?|centimet(?:er|re)s?|met(?:er|re)s?|kilomet(?:er|re)s?|milligrams?|kilograms?|grams?|millilit(?:er|re)s?|times|percent|mm|cm|km|ml|kg|mg|g|m)(?-u:\b))"
).unwrap()
});
static RESULT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)下沉|上升|下移|下降|变形|偏移|缩短|增长|增加|提升|降低|承重|承载|测得|减少|提高|节省|耗费|达到|实测|\b(?:dips?|rises?|sags?|sinks?|shortens?|deflects?|shifts?|increases?|decreases?|reduces?|improves?|saves?|gains?|supports?|holds?|withstands?|drops?|falls?|reaches?|measured)\b"
).unwrap()
});
static ABSOLUTE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)(?:零|完全无|绝不|毫无|完全不|百分之百)(?:下沉|变形|弯曲|形变|损耗|误差|风险|故障|失败)|(?:100[%％]|百分之百)(?:有效|成功|安全)|\b(?:(?:zero|no measurable|absolutely no) (?:sag(?:ging)?|deflection|loss|deformation|risk|error|failures?)|(?:complete|perfect|absolute) rigidity|100%\s+(?:effective|safe|success))\b"
).unwrap()
});

fn key(c: &regex::Captures<'_>) -> String {
    let n = c["n"].to_ascii_lowercase();
    let n = match n.as_str() {
        "一" | "one" => "1",
        "二" | "两" | "two" => "2",
        "三" | "three" => "3",
        "四" | "four" => "4",
        "五" | "five" => "5",
        "六" | "six" => "6",
        "七" | "seven" => "7",
        "八" | "eight" => "8",
        "九" | "nine" => "9",
        "十" | "ten" => "10",
        other => other,
    };
    let u = c["u"].to_ascii_lowercase();
    let u = match u.trim_end_matches('s') {
        "毫米" | "millimeter" | "millimetre" => "mm",
        "厘米" | "centimeter" | "centimetre" => "cm",
        "米" | "meter" | "metre" => "m",
        "千米" | "kilometer" | "kilometre" => "km",
        "克" | "gram" => "g",
        "公斤" | "千克" | "kilogram" => "kg",
        "毫克" | "milligram" => "mg",
        "毫升" | "milliliter" | "millilitre" => "ml",
        "倍" | "time" => "×",
        "％" | "percent" => "%",
        v => v,
    };
    format!("{n}{u}")
}

/// 小范围比对原文。只比较结果语境下的数值，焦距、取景、时间码及纯布景尺寸不单独触发。
pub(super) struct Evidence<'a> {
    source: &'a str,
    quantities: Vec<String>,
}

impl<'a> Evidence<'a> {
    pub(super) fn new(source: &'a str) -> Self {
        Self {
            source,
            quantities: MEASURE.captures_iter(source).map(|c| key(&c)).collect(),
        }
    }

    pub(super) fn question(&self, line: &str) -> Option<String> {
        for c in MEASURE.captures_iter(line) {
            let found = c.get(0)?;
            let prefix = &line[..found.start()];
            let clause = prefix
                .rsplit(['。', '；', '，', ';', ',', '\n', '.'])
                .next()?;
            let tail = &line[found.end()..];
            if RESULT
                .find_iter(clause)
                .any(|hit| clause[hit.end()..].chars().count() <= 22)
                && !tail.trim_start().to_ascii_lowercase().starts_with("lens")
                && !tail.starts_with("镜头")
                && !self.quantities.contains(&key(&c))
            {
                return Some(format!(
                    "「{}」可能把调度估计写成实测结果。请核对原文的条件和量值。",
                    found.as_str()
                ));
            }
        }
        let found = ABSOLUTE.find_iter(line).map(|m| m.as_str()).find(|text| {
            !self
                .source
                .to_ascii_lowercase()
                .contains(&text.to_ascii_lowercase())
        })?;
        Some(format!(
            "「{found}」是绝对表述。核对原文能证明的范围，区分一次观察和普遍结论。"
        ))
    }
}
