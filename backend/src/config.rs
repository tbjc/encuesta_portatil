use std::path::{Path, PathBuf};

use anyhow::Context;

pub const DEFAULT_BIND: &str = "0.0.0.0:8080";
pub const DEFAULT_TZ: &str = "America/Mexico_City";

const USAGE: &str = "\
Uso: encuestas-server [opciones]

Opciones:
  --bind <HOST:PUERTO>  Dirección de escucha (env ENCUESTAS_BIND, defecto 0.0.0.0:8080)
  --db <RUTA>           Base de datos SQLite (env ENCUESTAS_DB_PATH, defecto <exe>/data/encuestas.db)
  --tz <ZONA>           Zona horaria de presentación (env ENCUESTAS_TZ, defecto America/Mexico_City)
  -h, --help            Muestra esta ayuda";

#[derive(Debug, Clone)]
pub struct Config {
    pub bind: std::net::SocketAddr,
    pub db_path: PathBuf,
    pub timezone: String,
}

impl Config {
    pub fn load_from(args: Vec<String>) -> anyhow::Result<Self> {
        Self::from_sources(args, |name| std::env::var(name).ok(), default_db_path()?)
    }

    fn from_sources<I, F>(args: I, env: F, default_db: PathBuf) -> anyhow::Result<Self>
    where
        I: IntoIterator<Item = String>,
        F: Fn(&str) -> Option<String>,
    {
        let mut bind = env("ENCUESTAS_BIND").unwrap_or_else(|| DEFAULT_BIND.to_string());
        let mut db_path = env("ENCUESTAS_DB_PATH")
            .map(PathBuf::from)
            .unwrap_or(default_db);
        let mut timezone = env("ENCUESTAS_TZ").unwrap_or_else(|| DEFAULT_TZ.to_string());

        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--bind" => bind = args.next().context("--bind requiere un valor")?,
                "--db" => db_path = PathBuf::from(args.next().context("--db requiere un valor")?),
                "--tz" => timezone = args.next().context("--tz requiere un valor")?,
                "-h" | "--help" => {
                    println!("{USAGE}");
                    std::process::exit(0);
                }
                other => anyhow::bail!("argumento desconocido: {other}\n\n{USAGE}"),
            }
        }

        let bind = bind
            .parse()
            .with_context(|| format!("dirección de escucha inválida: {bind}"))?;

        Ok(Self {
            bind,
            db_path,
            timezone,
        })
    }
}

pub(crate) fn default_db_path() -> anyhow::Result<PathBuf> {
    let exe = std::env::current_exe().context("no se pudo resolver la ruta del ejecutable")?;
    db_path_near_exe(&exe)
}

fn db_path_near_exe(exe: &Path) -> anyhow::Result<PathBuf> {
    let dir = exe
        .parent()
        .context("la ruta del ejecutable no tiene directorio padre")?;
    Ok(dir.join("data").join("encuestas.db"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_env(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn defaults_when_nothing_is_configured() {
        let config = Config::from_sources(
            std::iter::empty(),
            no_env,
            PathBuf::from("data/encuestas.db"),
        )
        .unwrap();
        assert_eq!(config.bind.to_string(), DEFAULT_BIND);
        assert_eq!(config.timezone, DEFAULT_TZ);
        assert_eq!(config.db_path, PathBuf::from("data/encuestas.db"));
    }

    #[test]
    fn flags_override_environment() {
        let env = |name: &str| match name {
            "ENCUESTAS_BIND" => Some("127.0.0.1:9000".to_string()),
            "ENCUESTAS_TZ" => Some("UTC".to_string()),
            _ => None,
        };
        let args = vec![
            "--bind".to_string(),
            "127.0.0.1:9100".to_string(),
            "--db".to_string(),
            "otra.db".to_string(),
        ];
        let config = Config::from_sources(args, env, PathBuf::from("ignorada.db")).unwrap();
        assert_eq!(config.bind.to_string(), "127.0.0.1:9100");
        assert_eq!(config.timezone, "UTC");
        assert_eq!(config.db_path, PathBuf::from("otra.db"));
    }

    #[test]
    fn invalid_bind_is_rejected() {
        let args = vec!["--bind".to_string(), "sin-puerto".to_string()];
        assert!(Config::from_sources(args, no_env, PathBuf::from("x.db")).is_err());
    }

    #[test]
    fn default_db_lives_next_to_the_executable() {
        let path = db_path_near_exe(Path::new("C:/tools/encuestas-server.exe")).unwrap();
        assert_eq!(path, PathBuf::from("C:/tools/data/encuestas.db"));
    }
}
