// LauncherOption.if (resolução, modo janela, conta e idioma lidos pelo main.exe) e o
// registro HKCU\Software\Webzen\Mu\Config.
use crate::dirs;
use crate::store::store;
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};
use winreg::RegKey;

const FILE_NAME: &str = "LauncherOption.if";
const REGISTRY_PATH: &str = "Software\\Webzen\\Mu\\Config";

// Idioma do launcher -> idioma do cliente. index é o ID em Data/Custom/LangManager.xml
// (LauncherOption.if Language) e code é a pasta do Lang.mpr / Data/Local (registro LangSelection).
pub struct ClientLanguage {
    pub index: i64,
    pub code: &'static str,
}

pub fn client_language(language: &str) -> ClientLanguage {
    match language {
        "Spa" => ClientLanguage { index: 1, code: "Spn" },
        "Por" => ClientLanguage { index: 2, code: "Por" },
        _ => ClientLanguage { index: 0, code: "Eng" },
    }
}

fn language_for_client_index(index: &str) -> Option<&'static str> {
    match index {
        "0" => Some("Eng"),
        "1" => Some("Spa"),
        "2" => Some("Por"),
        _ => None,
    }
}

pub fn file_path() -> PathBuf {
    dirs::game_dir().join(FILE_NAME)
}

fn default_options() -> Map<String, Value> {
    let mut map = Map::new();
    map.insert("DevModeIndex".into(), json!("11"));
    map.insert("WindowMode".into(), json!("1"));
    map.insert("ID".into(), json!(""));
    map.insert("Language".into(), json!("0"));
    map
}

// Valor de uma opção como texto ("" se não existe)
fn text(options: &Map<String, Value>, key: &str) -> Option<String> {
    match options.get(key) {
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

// Linhas "Chave:valor"
pub fn read_launcher_options() -> Map<String, Value> {
    let Ok(content) = std::fs::read_to_string(file_path()) else {
        return default_options();
    };
    let mut options = Map::new();
    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() || !line.contains(':') {
            continue;
        }
        let mut parts = line.split(':');
        let key = parts.next().unwrap_or("").trim();
        let value = parts.next().unwrap_or("").trim();
        options.insert(key.to_string(), json!(value));
    }
    options
}

pub fn write_launcher_options(options: &Map<String, Value>) -> bool {
    let get = |key: &str, default: &str| text(options, key).unwrap_or_else(|| default.to_string());
    let content = format!(
        "DevModeIndex:{}\nWindowMode:{}\nID:{}\nLanguage:{}\n",
        get("DevModeIndex", "11"),
        get("WindowMode", "1"),
        get("ID", ""),
        get("Language", "0")
    );
    if std::fs::write(file_path(), content).is_err() {
        return false;
    }
    // Índice que o launcher gravou: outro valor no arquivo veio da tecla O do jogo
    if let Some(language) = text(options, "Language") {
        store().set("clientLanguageIndex", json!(language));
    }
    true
}

// Formato da janela de configurações -> LauncherOption.if
pub fn convert_from_game_settings(settings: &Value) -> Map<String, Value> {
    if let Some(lang) = settings.get("langSelection").and_then(Value::as_str) {
        store().set("gameLanguage", json!(lang));
    }
    let lang = settings.get("langSelection").and_then(Value::as_str).unwrap_or("");
    let mut map = Map::new();
    // Posição na lista de modos do monitor filtrada como o jogo (display.rs)
    map.insert(
        "DevModeIndex".into(),
        json!(settings.get("resolution").and_then(Value::as_i64).unwrap_or(11).to_string()),
    );
    // Sem tela cheia: o jogo abre sempre em janela, com ou sem moldura ([Game] Windowless)
    map.insert("WindowMode".into(), json!("1"));
    if let Some(windowless) = settings.get("windowless").and_then(Value::as_i64) {
        write_windowless(windowless != 0);
    }
    map.insert("ID".into(), json!(settings.get("ID").and_then(Value::as_str).unwrap_or("")));
    map.insert("Language".into(), json!(client_language(lang).index.to_string()));
    map
}

// LauncherOption.if -> formato da janela de configurações
pub fn convert_to_game_settings(options: &Map<String, Value>) -> Value {
    let file_language = text(options, "Language");

    // A janela da tecla O do jogo (AsgardCustom.dll) também troca o idioma e grava o
    // Language do arquivo; se ele não é mais o que o launcher gravou, vale o do jogo
    if let (Some(written), Some(current)) = (store().get_str("clientLanguageIndex"), &file_language) {
        if &written != current {
            if let Some(from_game) = language_for_client_index(current) {
                store().set("gameLanguage", json!(from_game));
                store().set("clientLanguageIndex", json!(current));
            }
        }
    }

    // Idioma salvo pelo launcher; sem ele, a ordem das versões antigas (0 Eng, 1 Por, 2 Spa)
    let language = store()
        .get_str("gameLanguage")
        .filter(|lang| !lang.is_empty())
        .or_else(|| match &file_language {
            None => Some("Eng".to_string()),
            Some(index) => match index.trim().parse::<i64>() {
                Ok(0) => Some("Eng".to_string()),
                Ok(1) => Some("Por".to_string()),
                Ok(2) => Some("Spa".to_string()),
                _ => None,
            },
        });

    let number = |key: &str, default: i64| -> Value {
        match text(options, key) {
            Some(value) => value.trim().parse::<i64>().map(|n| json!(n)).unwrap_or(Value::Null),
            None => json!(default),
        }
    };

    // WindowMode:0 = "Tela cheia" dos launchers antigos: a AsgardCustom.dll abre sem moldura
    let old_full_screen = text(options, "WindowMode").map(|v| v.trim() == "0").unwrap_or(false);

    json!({
        "resolution": number("DevModeIndex", 11),
        "windowMode": 1,
        "windowless": if old_full_screen || read_windowless() { 1 } else { 0 },
        "musicOnOFF": 1,
        "soundOnOFF": 1,
        "volumeLevel": 10,
        "langSelection": language,
        "ID": text(options, "ID").unwrap_or_default()
    })
}

// Idioma atual do launcher (lê o arquivo: a tecla O do jogo pode ter mudado)
pub fn current_language() -> String {
    let settings = convert_to_game_settings(&read_launcher_options());
    crate::i18n::normalize(settings.get("langSelection").and_then(Value::as_str).unwrap_or("")).to_string()
}

// ===== Janela com ou sem moldura (AsgardCustom.dll) =====
//
// A AsgardCustom.dll guarda as opções em HKCU\Software\AsgardMU\Options\<pasta do jogo>, com "/"
// no lugar de "\" e "/" no fim (ex.: "C:/AsgardMU/"). Na primeira abertura ela cria a chave com
// o [Game] do configs.ini e apaga o arquivo. A tecla O do jogo também troca o Windowless.
const CLIENT_OPTIONS_PATH: &str = "Software\\AsgardMU\\Options";
const CLIENT_INI: &str = "configs.ini";
const WINDOWLESS: &str = "Windowless";

fn client_key_name() -> String {
    let mut name = dirs::game_dir().to_string_lossy().replace('\\', "/");
    if !name.ends_with('/') {
        name.push('/');
    }
    name
}

// Chave do cliente desta pasta (o caminho do Windows não diferencia maiúsculas)
fn client_options_key(write: bool) -> Option<RegKey> {
    let flags = if write { KEY_READ | KEY_SET_VALUE } else { KEY_READ };
    let options = RegKey::predef(HKEY_CURRENT_USER).open_subkey(CLIENT_OPTIONS_PATH).ok()?;
    let wanted = client_key_name().to_lowercase();
    let name = options
        .enum_keys()
        .filter_map(Result::ok)
        .find(|name| name.to_lowercase() == wanted)?;
    options.open_subkey_with_flags(name, flags).ok()
}

// Valor do [Game] do configs.ini (antes da primeira abertura do jogo)
fn ini_game_value(content: &str, name: &str) -> Option<String> {
    let mut in_game = false;
    for line in content.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_game = line.eq_ignore_ascii_case("[Game]");
        } else if in_game {
            if let Some((key, value)) = line.split_once('=') {
                if key.trim().eq_ignore_ascii_case(name) {
                    return Some(value.trim().to_string());
                }
            }
        }
    }
    None
}

// Troca (ou põe) "name=value" no [Game] do configs.ini
fn ini_set_game_value(content: &str, name: &str, value: &str) -> String {
    let entry = format!("{name}={value}");
    let mut lines: Vec<String> = content.lines().map(str::to_string).collect();
    let mut in_game = false;
    let mut game_end = None;
    for (i, line) in lines.iter_mut().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            if in_game {
                break;
            }
            in_game = trimmed.eq_ignore_ascii_case("[Game]");
            if in_game {
                game_end = Some(i + 1);
            }
        } else if in_game {
            if let Some((key, _)) = trimmed.split_once('=') {
                if key.trim().eq_ignore_ascii_case(name) {
                    *line = entry;
                    return lines.join("\r\n") + "\r\n";
                }
            }
            if !trimmed.is_empty() {
                game_end = Some(i + 1);
            }
        }
    }
    match game_end {
        Some(at) => lines.insert(at, entry),
        None => {
            lines.push("[Game]".into());
            lines.push(entry);
        }
    }
    lines.join("\r\n") + "\r\n"
}

pub fn read_windowless() -> bool {
    let value = match client_options_key(false) {
        Some(key) => key.get_value::<String, _>(WINDOWLESS).ok(),
        None => std::fs::read_to_string(dirs::game_dir().join(CLIENT_INI))
            .ok()
            .and_then(|content| ini_game_value(&content, WINDOWLESS)),
    };
    value.and_then(|v| v.trim().parse::<i64>().ok()).map(|n| n != 0).unwrap_or(false)
}

pub fn write_windowless(windowless: bool) -> bool {
    let value = if windowless { "1" } else { "0" };
    if let Some(key) = client_options_key(true) {
        return key.set_value(WINDOWLESS, &value).is_ok();
    }
    // O jogo ainda não abriu nesta pasta: a DLL lê o configs.ini na primeira abertura
    let path = dirs::game_dir().join(CLIENT_INI);
    let content = std::fs::read_to_string(&path).unwrap_or_default();
    std::fs::write(&path, ini_set_game_value(&content, WINDOWLESS, value)).is_ok()
}

// ===== Registro =====

pub fn write_registry_string(name: &str, value: &str) -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(REGISTRY_PATH)
        .and_then(|(key, _)| key.set_value(name, &value))
        .is_ok()
}

fn write_registry_dword(name: &str, value: u32) -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(REGISTRY_PATH)
        .and_then(|(key, _)| key.set_value(name, &value))
        .is_ok()
}

pub fn read_game_settings() -> Value {
    let mut settings = Map::new();
    let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(REGISTRY_PATH) else {
        return Value::Object(settings);
    };
    for (name, field) in [
        ("Resolution", "resolution"),
        ("WindowMode", "windowMode"),
        ("MusicOnOFF", "musicOnOFF"),
        ("SoundOnOFF", "soundOnOFF"),
        ("VolumeLevel", "volumeLevel"),
    ] {
        if let Ok(value) = key.get_value::<u32, _>(name) {
            settings.insert(field.into(), json!(value));
        }
    }
    if let Ok(value) = key.get_value::<String, _>("LangSelection") {
        settings.insert("langSelection".into(), json!(value));
    }
    Value::Object(settings)
}

pub fn write_game_settings(settings: &Value) -> bool {
    let mut ok = true;
    for (name, field) in [
        ("Resolution", "resolution"),
        ("WindowMode", "windowMode"),
        ("MusicOnOFF", "musicOnOFF"),
        ("SoundOnOFF", "soundOnOFF"),
        ("VolumeLevel", "volumeLevel"),
    ] {
        if let Some(value) = settings.get(field).and_then(Value::as_u64) {
            ok &= write_registry_dword(name, value as u32);
        }
    }
    if let Some(value) = settings.get("langSelection").and_then(Value::as_str) {
        ok &= write_registry_string("LangSelection", value);
    }
    ok
}
