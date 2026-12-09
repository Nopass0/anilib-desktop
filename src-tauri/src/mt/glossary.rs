//! Glossary of frequent on-screen phrases in anime (title cards, end cards, signs).
//!
//! Pivot translation (Japanese → English → Russian) handles these stock phrases poorly
//! ("つづく" literally becomes "I'll go on"), so exact matches are answered from this table
//! instantly and with the conventional Russian wording.

/// `(Japanese or English phrase, Russian)` pairs. Matching ignores spaces and trailing punctuation.
const ENTRIES: &[(&str, &str)] = &[
    ("つづく", "Продолжение следует"),
    ("続く", "Продолжение следует"),
    ("to be continued", "Продолжение следует"),
    ("次回予告", "Анонс следующей серии"),
    ("次回", "В следующей серии"),
    ("予告", "Анонс"),
    ("最終回", "Последняя серия"),
    ("最終話", "Последняя серия"),
    ("第1話", "Серия 1"),
    ("おわり", "Конец"),
    ("終わり", "Конец"),
    ("完", "Конец"),
    ("fin", "Конец"),
    ("the end", "Конец"),
    ("next episode", "Следующая серия"),
    ("提供", "Спонсоры"),
    ("生徒会室", "Кабинет студсовета"),
    ("生徒会", "Студсовет"),
    ("職員室", "Учительская"),
    ("保健室", "Медпункт"),
    ("図書室", "Библиотека"),
    ("屋上", "Крыша"),
    ("体育館", "Спортзал"),
    ("教室", "Класс"),
    ("立入禁止", "Вход воспрещён"),
    ("関係者以外立入禁止", "Посторонним вход воспрещён"),
    ("危険", "Опасно"),
    ("注意", "Внимание"),
    ("出口", "Выход"),
    ("入口", "Вход"),
    ("非常口", "Запасный выход"),
    ("営業中", "Открыто"),
    ("準備中", "Закрыто"),
    ("休業", "Выходной"),
    ("駅", "Станция"),
    ("病院", "Больница"),
    ("警察", "Полиция"),
    ("文化祭", "Школьный фестиваль"),
    ("体育祭", "Спортивный фестиваль"),
    ("数日後", "Несколько дней спустя"),
    ("翌日", "На следующий день"),
    ("翌朝", "На следующее утро"),
    ("その頃", "Тем временем"),
    ("一方", "Тем временем"),
    ("回想", "Воспоминание"),
];

/// Normalises a phrase for lookup: lowercase, no whitespace, no trailing punctuation.
///
/// # Arguments
/// * `s` – raw text.
pub fn normalize(s: &str) -> String {
    let t: String = s.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase();
    t.trim_end_matches(['.', '!', '?', '…', '。', '！', '？', '・', '～', '~', '…']).to_owned()
}

/// Looks up a phrase.
///
/// # Arguments
/// * `text` – recognised text (one line).
///
/// # Returns
/// The Russian translation if the whole line is a known phrase.
pub fn lookup(text: &str) -> Option<&'static str> {
    let key = normalize(text);
    if key.is_empty() {
        return None;
    }
    ENTRIES.iter().find(|(k, _)| normalize(k) == key).map(|(_, v)| *v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_stock_phrases_with_noise() {
        assert_eq!(lookup("つ づ く"), Some("Продолжение следует"));
        assert_eq!(lookup("To be continued..."), Some("Продолжение следует"));
        assert_eq!(lookup("次回予告！"), Some("Анонс следующей серии"));
        assert_eq!(lookup("全く知らない"), None);
        assert_eq!(lookup("   "), None);
    }
}
