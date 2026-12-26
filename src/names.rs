//! Finds a column from the name that somebody typed.

use crate::text::Line;

/// Case, spaces and symbols do not matter: `container-id` is `CONTAINER ID` and `cpu` is `%CPU`.
fn simplify(name: &str) -> String {
    let letters: String = name.chars().filter(|c| c.is_alphanumeric()).collect();
    if letters.is_empty() {
        return name.to_string();
    }
    letters.to_lowercase()
}

/// True if the line has every one of these names, as whole words.
pub fn has_all_names(line: &Line, wanted: &[&str]) -> bool {
    let words: Vec<String> = line.words().iter().map(|word| simplify(line.slice(word.start, word.end))).collect();
    wanted.iter().all(|name| {
        let name = simplify(name);
        (0..words.len()).any(|start| starts_with_words(&words[start..], &name))
    })
}

fn starts_with_words(words: &[String], name: &str) -> bool {
    let mut joined = String::new();
    for word in words {
        joined.push_str(word);
        if joined.len() >= name.len() {
            return joined == name;
        }
    }
    false
}

/// The position of the column: by its exact name, the same in other case, its simplified name, the
/// start of its name, or its number.
pub fn find_column(names: &[String], wanted: &str) -> Result<usize, String> {
    let simple = simplify(wanted);
    let lowercase = wanted.to_lowercase();
    let rules: [&dyn Fn(&str) -> bool; 4] = [
        &|name| name == wanted,
        &|name| name.to_lowercase() == lowercase,
        &|name| !name.is_empty() && simplify(name) == simple,
        &|name| !simple.is_empty() && simplify(name).starts_with(&simple),
    ];
    for rule in rules {
        let matches: Vec<usize> = (0..names.len()).filter(|index| rule(&names[*index])).collect();
        match matches.as_slice() {
            [] => {}
            [index] => return Ok(*index),
            several => return Err(ambiguous(names, wanted, several)),
        }
    }
    match wanted.parse::<usize>() {
        Ok(number) if (1..=names.len()).contains(&number) => Ok(number - 1),
        _ => Err(format!("there is no column '{wanted}'. The columns are: {}", names.join(", "))),
    }
}

fn ambiguous(names: &[String], wanted: &str, matches: &[usize]) -> String {
    let options: Vec<String> = matches.iter().map(|index| format!("{} ({})", names[*index], index + 1)).collect();
    format!("'{wanted}' can be more than one column: {}. Use its number", options.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn symbols_case_and_spaces_do_not_matter() {
        let columns = names(&["CONTAINER ID", "%CPU", "Mounted on"]);
        assert_eq!(find_column(&columns, "container-id"), Ok(0));
        assert_eq!(find_column(&columns, "cpu"), Ok(1));
        assert_eq!(find_column(&columns, "mounted"), Ok(2));
    }

    #[test]
    fn an_exact_name_wins_over_a_longer_one() {
        assert_eq!(find_column(&names(&["NAMESPACE", "NAME"]), "name"), Ok(1));
    }

    #[test]
    fn a_symbol_tells_two_names_apart() {
        let columns = names(&["USED", "%USED"]);
        assert_eq!(find_column(&columns, "used"), Ok(0));
        assert_eq!(find_column(&columns, "%used"), Ok(1));
    }

    #[test]
    fn a_name_that_fits_two_columns_is_an_error() {
        let error = find_column(&names(&["Local", "Local"]), "local").unwrap_err();
        assert!(error.contains("Local (1), Local (2)"), "{error}");
    }

    #[test]
    fn a_missing_column_shows_the_ones_there_are() {
        let error = find_column(&names(&["PID", "TTY"]), "cpu").unwrap_err();
        assert!(error.contains("PID, TTY"), "{error}");
    }
}
