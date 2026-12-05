use std::path::PathBuf;

use anyhow::Context;
use serde_json::json;

use crate::{auth, config, db};

const USAGE: &str = "\
Uso: encuestas-server create-admin --username <usuario> [opciones]

Opciones:
  --username <usuario>      Nombre de usuario del administrador (obligatorio)
  --display-name <nombre>   Nombre visible (por defecto, el usuario)
  --db <RUTA>               Base de datos SQLite (env ENCUESTAS_DB_PATH)
  -h, --help                Muestra esta ayuda

La contraseña se solicita de forma interactiva y nunca se pasa por argumento.";

pub async fn create_admin(args: &[String]) -> anyhow::Result<()> {
    let mut username = None;
    let mut display_name = None;
    let mut db_path = None;

    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--username" => {
                username = Some(args.next().context("--username requiere un valor")?.clone());
            }
            "--display-name" => {
                display_name = Some(
                    args.next()
                        .context("--display-name requiere un valor")?
                        .clone(),
                );
            }
            "--db" => {
                db_path = Some(PathBuf::from(
                    args.next().context("--db requiere un valor")?,
                ));
            }
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            other => anyhow::bail!("argumento desconocido: {other}\n\n{USAGE}"),
        }
    }

    let username = username.context("falta --username")?;
    let username = auth::validate_username(&username)
        .map_err(|error| anyhow::anyhow!("{error}"))?
        .to_string();
    let display_name = display_name
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| username.clone());

    let password = rpassword::prompt_password(format!("Contraseña para {username}: "))
        .context("no se pudo leer la contraseña")?;
    let confirmation = rpassword::prompt_password("Repite la contraseña: ")
        .context("no se pudo leer la contraseña")?;
    if password != confirmation {
        anyhow::bail!("las contraseñas no coinciden");
    }
    auth::validate_new_password(&password).map_err(|error| anyhow::anyhow!("{error}"))?;

    let db_path = match db_path {
        Some(path) => path,
        None => config::default_db_path()?,
    };
    if let Some(directory) = db_path.parent() {
        std::fs::create_dir_all(directory)
            .with_context(|| format!("no se pudo crear {}", directory.display()))?;
    }

    let pool = db::connect(&db_path).await?;
    db::migrate(&pool).await?;

    let existing: Option<i64> = sqlx::query_scalar("SELECT id FROM users WHERE username = ?")
        .bind(&username)
        .fetch_optional(&pool)
        .await?;
    if existing.is_some() {
        anyhow::bail!("el usuario '{username}' ya existe");
    }

    let password_hash = auth::password::hash_password(&password)?;
    let mut transaction = pool.begin().await?;

    let result =
        sqlx::query("INSERT INTO users (username, display_name, password_hash) VALUES (?, ?, ?)")
            .bind(&username)
            .bind(&display_name)
            .bind(&password_hash)
            .execute(&mut *transaction)
            .await?;
    let user_id = result.last_insert_rowid();

    sqlx::query(
        "INSERT INTO user_roles (user_id, role_id)
         SELECT ?, id FROM roles WHERE code = 'administrator'",
    )
    .bind(user_id)
    .execute(&mut *transaction)
    .await?;

    sqlx::query(
        "INSERT INTO audit_logs (actor_user_id, action, entity_type, entity_id, detail_json)
         VALUES (NULL, 'user.create', 'user', ?, ?)",
    )
    .bind(user_id)
    .bind(
        json!({
            "username": username,
            "role": "administrator",
            "source": "bootstrap"
        })
        .to_string(),
    )
    .execute(&mut *transaction)
    .await?;

    transaction.commit().await?;

    println!("Administrador '{username}' creado en {}", db_path.display());
    Ok(())
}
