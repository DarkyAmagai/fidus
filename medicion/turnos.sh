#!/bin/sh
# Conecta `bucle --ia` con alguien que responde a mano: deja el pedido en un archivo
# y espera la respuesta en otro. Uso: turnos.sh CARPETA
set -eu
mkdir -p "$1"
cat > "$1/$FIDUS_INTENTO.pedido.md"
until [ -f "$1/$FIDUS_INTENTO.txt" ]; do sleep 0.3; done
cat "$1/$FIDUS_INTENTO.txt"
