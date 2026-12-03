---
navigation:
  title: "config"
  parent: index.md
  position: 1
  icon: enderio:yeta_wrench
level: 4
---
# config

**Uso:**

- `/enderio config list [sección]`: las secciones (`<archivo>.<sección>`, como `enderiomachines.wireless`) o las claves de una; una parte del nombre encuentra las secciones que la contienen.
- `/enderio config get <sección> <clave>`: el valor con su comentario.
- `/enderio config set <sección> <clave> <valor>`: fija un valor. Se usa al instante y no se escribe en el archivo hasta guardar. Un valor que se elige de una lista debe ser uno de ellos.
- `/enderio config save`: escribe los archivos de configuración.
- `/enderio config help [página]`: cómo funciona el comando, páginas 0 a 4.

Un valor que el servidor sincroniza llega a los jugadores al entrar de nuevo; el que el cliente guarda para sí (dibujo, descripciones) no cambia nada en un servidor.
