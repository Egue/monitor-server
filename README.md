# 🛡️ Sentinel — Monitor de servidores Linux con alertas Telegram

## ¿Qué monitorea?
- 🔑 Logins SSH exitosos
- 🚨 Intentos SSH fallidos / fuerza bruta
- 🔥 CPU > 80%
- 🧠 RAM > 90%
- 💾 Disco > 85%
- ⚠️ Servicios caídos (nginx, postgresql, redis, etc.)

---

## Paso 1 — Crear tu bot de Telegram

1. Abre Telegram y busca `@BotFather`
2. Escribe `/newbot` y sigue las instrucciones
3. Guarda el **token** que te da (ej: `123456:ABCdef...`)
4. Para obtener tu **chat_id**:
   - Busca `@userinfobot` en Telegram
   - Escríbele cualquier mensaje
   - Te responde con tu ID (ej: `987654321`)

---

## Paso 2 — Configurar el código

Edita `src/main.rs` y reemplaza:

```rust
const TELEGRAM_BOT_TOKEN: &str = "TU_BOT_TOKEN_AQUI";
const TELEGRAM_CHAT_ID: &str   = "TU_CHAT_ID_AQUI";
```

Opcional — ajusta umbrales:
```rust
const CPU_THRESHOLD:  f32 = 80.0;   // % de CPU
const RAM_THRESHOLD:  f64 = 90.0;   // % de RAM
const DISK_THRESHOLD: f64 = 85.0;   // % de disco
```

Opcional — agrega servicios a vigilar en `check_services()`:
```rust
let services = ["nginx", "postgresql", "mysql", "redis", "docker"];
```

Si usas RHEL/CentOS, cambia el log:
```rust
const AUTH_LOG_PATH: &str = "/var/log/secure";
```

---

## Paso 3 — Compilar

### En el mismo servidor Linux:
```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source $HOME/.cargo/env
cargo build --release
```

### Cross-compilar desde Windows (target Linux):
```powershell
rustup target add x86_64-unknown-linux-musl
cargo build --release --target x86_64-unknown-linux-musl
```
> Necesitas WSL o Docker con la toolchain de musl para el linker.

---

## Paso 4 — Instalar en el servidor

```bash
# Copiar binario
scp target/release/sentinel usuario@tu-servidor:/usr/local/bin/sentinel
ssh usuario@tu-servidor "chmod +x /usr/local/bin/sentinel"

# Instalar como servicio systemd
scp sentinel.service usuario@tu-servidor:/etc/systemd/system/

ssh usuario@tu-servidor << 'EOF'
systemctl daemon-reload
systemctl enable sentinel
systemctl start sentinel
systemctl status sentinel
EOF
```

---

## Comandos útiles

```bash
# Ver logs en tiempo real
journalctl -u sentinel -f

# Reiniciar
systemctl restart sentinel

# Detener
systemctl stop sentinel

# Ver estado
systemctl status sentinel
```

---

## Estructura del proyecto

```
sentinel/
├── Cargo.toml          # Dependencias
├── src/
│   └── main.rs         # Código principal
├── sentinel.service    # Servicio systemd
└── README.md
```
