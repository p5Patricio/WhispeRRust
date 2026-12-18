# WhispeRRust — Landing Page

Sitio oficial de WhispeRRust (dictado por voz local para Windows en Rust + Tauri 2). Construido con Vite, React 19 y TypeScript.

## Stack

Vite, React 19, TypeScript, `oxlint` y **PNPM** (obligatorio para todo trabajo en este directorio — ver `AGENTS.md` en la raíz del repo).

## Desarrollo local

```bash
pnpm install
pnpm dev        # http://localhost:5173
pnpm lint       # oxlint
```

## Build y deploy

1. `pnpm build` — ejecuta `tsc -b && vite build` y genera el sitio estático en `../docs`. `vite.config.ts` tiene `emptyOutDir: true`, por lo que limpia `../docs` en cada build y copia todo el contenido de `web/public/` (incluido `CNAME`).
2. `pnpm preview` — verificar localmente el build antes de commitear.
3. GitHub Pages sirve directamente `main:/docs` bajo el dominio configurado en `web/public/CNAME`.

Sitio en producción: https://whisperkey.symmetricalcode.com/
