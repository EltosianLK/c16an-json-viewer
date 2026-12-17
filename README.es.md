<p align="center"><img src="docs/logo-c16an.png" alt="c16an" width="320"></p>

# c16an JSON Viewer — visor de archivos JSON muy grandes (Rust)

[Tiếng Việt](README.md) · [English](README.en.md) · [한국어](README.ko.md) · [中文](README.zh.md) · [Français](README.fr.md) · **Español**

Una aplicación de escritorio para ver archivos JSON de 1 GB a 50 GB, con una herramienta de línea de comandos.
Diseño:

- El archivo se **mapea en memoria** (mmap); nunca se carga entero en la RAM.
- Un **índice estructural de una sola pasada** guarda solo los contenedores (`{}`/`[]`), 32 bytes cada uno.
- **Árbol perezoso**: los hijos solo se recorren al expandir un nodo. Los arrays/objetos grandes se dividen en
  **grupos de rango** anidados `[0 … 999]`, así que expandir un array de decenas de millones de elementos es
  instantáneo.
- **Desplazamiento virtualizado**: solo se dibujan las filas visibles.
- **La búsqueda se ejecuta en segundo plano** y expande el árbol hasta la coincidencia; **Buscar todo** lista
  todas las coincidencias (ruta, línea) en una tabla; el JSONPath copiado funciona tal cual con el comando `get`.
- **Un solo ejecutable, `c16an-json-viewer`**, para la interfaz y la línea de comandos.
- **Idiomas de la interfaz**: Tiếng Việt, English, 한국어, 中文, Français, Español (menú **Ver → Idioma**).

![Pantalla de bienvenida](docs/gui-man-hinh-chao.png)
![Navegación por el árbol](docs/gui-dieu-huong.png)
![Búsqueda](docs/gui-tim-kiem.png)
![Tema claro](docs/gui-giao-dien-sang.png)

## Estructura

| Crate | Función |
|---|---|
| `crates/jv-core` | Toda la lógica, sin dependencia de la interfaz: `source` (mmap, BOM), `scan`, `index` (StructuralIndex), `navigator` (recorrido de hijos + puntos de control), `tree` (TreeModel, grupos de rango, reveal), `path` (JSONPath), `preview`, `search`, `i18n` (traducciones). |
| `crates/jv-gui` | Binario `c16an-json-viewer`: sin comando → interfaz; `index`/`get`/`gen`… → línea de comandos. Capa de interfaz delgada (eframe/egui): `job` (hilos en segundo plano), `document`, `app` (estado), `command` (comandos compartidos por menús/atajos/botones), `theme` (colores c16an claro/oscuro), `view` (diseño, árbol, detalles), `chrome` (menús, pantalla de bienvenida), `help` (guía y licencias integradas), `settings` (idioma guardado). |
| `crates/jv-cli` | Biblioteca con los comandos `index`, `get`, `gen`… (compartida) y un binario `jv-cli` aparte para desarrollo/scripts. |

Las decisiones de diseño están en [`DECISIONS.md`](DECISIONS.md) y las mediciones de rendimiento en
[`BENCHMARK.md`](BENCHMARK.md) (ambos en vietnamita).

## Descarga

En la página **Releases** del repositorio hay versiones para Windows de 64 bits listas para usar (sin
instalación): `c16an-JSON-Viewer-…-win64.zip` contiene un único `c16an-json-viewer.exe` independiente.
Descomprímalo y ejecútelo; la guía, las licencias, el icono y las fuentes están integrados en el exe (menú
**Ayuda**).

## Compilación

Requiere Rust ≥ 1.95 (el mínimo que necesita egui 0.38; probado con 1.97).

```bash
cargo build --release
# binario principal: target/release/c16an-json-viewer (interfaz + línea de comandos)
# además target/release/jv-cli (solo línea de comandos)
```

**Windows:** compile directamente con `cargo build --release` en Windows, o con compilación cruzada desde Linux:

```bash
rustup target add x86_64-pc-windows-gnu && sudo apt install gcc-mingw-w64-x86-64
cargo build --release --target x86_64-pc-windows-gnu
```

`c16an-json-viewer.exe` solo necesita las DLL incluidas en Windows 10/11; la interfaz usa DirectX 12 o Vulkan.
Es una aplicación de consola para que el modo de línea de comandos pueda imprimir su salida, admitir la
redirección `>` y devolver códigos de salida correctos. Al hacer doble clic para abrir la interfaz, la ventana
de consola que crea Windows se cierra de inmediato (puede aparecer un instante).

**Linux:** la interfaz usa el renderizador wgpu, por lo que necesita `libxkbcommon-x11` y un controlador Vulkan
u OpenGL. Por ejemplo, en Debian/Ubuntu: `sudo apt install libxkbcommon-x11-0 mesa-vulkan-drivers`. El diálogo
de abrir archivo (rfd) usa xdg-desktop-portal y, si no está, `zenity`. Sin ninguno de los dos se pueden abrir
archivos arrastrándolos o pasando la ruta por la línea de comandos.

Controles de calidad:

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test                                   # unitarias + proptest + pruebas de interfaz sin pantalla
cargo test --release -- --ignored --nocapture   # pruebas pesadas: archivo disperso > 4 GB, array de 50 millones de elementos
```

## Uso de la interfaz

```bash
c16an-json-viewer [archivo.json]
```

Abra un archivo con el botón **Abrir archivo…** de la pantalla de bienvenida, el menú **Archivo → Abrir
archivo…**, `Ctrl+O`, o arrastrándolo a la ventana (al arrastrar aparece «Suelte el archivo para abrirlo»).
Durante la indexación, una barra de progreso muestra el %, los MB/s y un botón para cancelar; la ventana sigue
respondiendo. Abrir otro archivo durante una indexación cancela la anterior.

### Idioma

La interfaz está disponible en **Tiếng Việt, English, 한국어, 中文, Français y Español**. Elíjalo en **Ver →
Idioma / Language** o en la lista desplegable de la pantalla de bienvenida. La elección se aplica al momento y
se recuerda (`%APPDATA%\c16an-json-viewer\settings.txt` en Windows,
`~/.config/c16an-json-viewer/settings.txt` en Linux). El separador de miles es `.` en vietnamita y en español,
un espacio en francés y `,` en los demás idiomas. El chino y el coreano usan un subconjunto integrado de Noto
Sans CJK: no hay que instalar fuentes.

La línea de comandos (`check`, `find`, `csv`…) siempre muestra sus mensajes en vietnamita.

| Tecla | Acción |
|---|---|
| `↑` / `↓` | Seleccionar la fila anterior / siguiente |
| `→` / `Intro` | Expandir el nodo (si ya está expandido, ir a su primer hijo) |
| `←` | Contraer el nodo (si ya está contraído, ir a su padre) |
| `RePág` / `AvPág` | Saltar 20 filas |
| `Inicio` / `Fin` | Primera / última fila |
| `Ctrl+O` | Abrir archivo |
| `Ctrl+F` | Ir al cuadro de búsqueda (`Intro` para buscar) |
| `F3` | Buscar siguiente; al final del archivo vuelve al principio |
| `Ctrl+Mayús+F` | Buscar todo: lista todas las coincidencias bajo el árbol |
| `Alt+C` | Activar / desactivar distinguir mayúsculas (botón **Aa**) |
| `Alt+D` | Activar / desactivar ignorar acentos (botón **Ignorar acentos**) |
| `F3` / `Mayús+F3` (lista «Buscar todo» abierta) | Resultado siguiente / anterior de la lista |
| `Ctrl+T` | Ver el array seleccionado como tabla / volver al árbol |
| `Ctrl+C` | Copiar el JSONPath del nodo seleccionado |
| `F7` | Validar la estructura JSON (línea y columna del error) |
| `F2` | Editar el valor del nodo seleccionado |
| `Insert` / `Supr` | Insertar un elemento después / eliminar el nodo seleccionado |
| `Ctrl+Z` / `Ctrl+Y` | Deshacer / rehacer |
| `Ctrl+S` / `Ctrl+Mayús+S` | Guardar / Guardar como… |
| `Ctrl +` / `Ctrl −` / `Ctrl+0` | Ampliar / reducir / tamaño predeterminado |
| Clic | Seleccionar una fila (en cualquier parte); clic en la flecha o doble clic para expandir/contraer |

Barra de menús:
- **Archivo**: Abrir archivo…, Guardar, Guardar como…, Salir.
- **Editar**: Deshacer, Rehacer, Editar valor…, Renombrar clave…, Insertar elemento después…, Añadir elemento
  al final…, Eliminar, Buscar…, Buscar siguiente, Buscar todo, Distinguir mayúsculas, Ignorar acentos, Copiar
  ruta, Copiar valor.
- **Ver**: Ver como tabla / Volver al árbol (`Ctrl+T`), Contraer todo, tema oscuro/claro (por defecto sigue al
  sistema), ampliar/reducir, Idioma.
- **Herramientas**: Validar estructura JSON (`F7`), Exportar compacto…, Exportar con formato con sangría de 2
  espacios, 4 espacios o tabulaciones, Exportar tabla a CSV…, Estadísticas de campos del array, Comprimir en
  .zip.
- **Ayuda**: Guía de uso (en el idioma de la interfaz), Atajos de teclado, Licencias, invitar un café al autor
  (abre la página de MoMo).

Los elementos no disponibles, por ejemplo antes de abrir un archivo, aparecen en gris.

### Búsqueda

| Escrito en el cuadro de búsqueda | Encuentra | Ejemplo |
|---|---|---|
| `KH0001` | todo lo que **contiene** el texto (claves, cadenas, números…) | `KH0001`, `KH00012`, `"maKH0001x"` |
| `"KH0001"` (entre comillas dobles) | solo claves o valores **exactamente iguales** | `"KH0001"`; no `KH00012` |
| `"300"` | números, cadenas o claves exactamente iguales a 300 | `300`, `"300"`; no `3000`, `-300` |
| `"true"`, `"null"` | el valor `true` / `null` | |

**Mayúsculas**: por defecto la búsqueda **no distingue mayúsculas**, también en letras acentuadas: `hà nội`
coincide con `HÀ NỘI`, `Hà Nội`; `đ` con `Đ`. Pulse **Aa** junto al cuadro de búsqueda (o `Alt+C`) para
distinguirlas; se aplica a la búsqueda normal, la exacta y Buscar todo.

**Ignorar acentos**: pulse **Ignorar acentos** (o `Alt+D`) para no distinguir los diacríticos vietnamitas:
`ha noi` coincide con `Hà Nội`, `HÀ NỘI`; `da nang` con `Đà Nẵng` (`d` con `đ`). Funciona con formas
precompuestas y descompuestas (NFC / NFD: letra base más signos separados, habitual en datos copiados de macOS
o Word). Una consulta con acentos también vale: con la opción activa, `Hà Nội` se comporta como `ha noi`.
Desactivado por defecto.

`F3` busca la siguiente coincidencia y vuelve al principio al llegar al final; la barra de estado muestra el
modo activo, p. ej. «(coincidencia exacta, distinguir mayúsculas)».

**Buscar todo** (botón junto al cuadro de búsqueda o `Ctrl+Mayús+F`) abre una tabla de resultados bajo el
árbol: cada fila muestra el número de línea en el archivo, el JSONPath y una vista previa del valor; los
resultados aparecen mientras se busca, y **Cancelar** detiene la búsqueda conservando lo encontrado. Haga clic
en una fila (o `F3` / `Mayús+F3`) para ir al nodo. Varias coincidencias dentro de un mismo valor cuentan una
vez. Como máximo 10 000 resultados; si hay más, la tabla lo indica y pide acotar la búsqueda (p. ej. con
comillas). **Copiar lista** copia en formato TSV, listo para pegar en Excel. La tabla se cierra al editar los
datos o abrir otro archivo.

La interfaz usa **Roboto**, los datos JSON **Roboto Mono**, y un subconjunto de **Noto Sans CJK** para el texto
chino/coreano de la interfaz. Todo está integrado en el programa (no depende de las fuentes instaladas).

El panel derecho muestra la ruta, el tipo y el tamaño del nodo seleccionado; si es una cadena, muestra también
la **longitud** del texto decodificado en caracteres y en bytes UTF-8 (como `LENGTH` / `LENGTHB` de Oracle:
`"Hà Nội"` → 6 caracteres · 9 bytes). Los valores ≤ 1 MB se muestran con formato, conservando el orden de las
claves y la escritura original de números/cadenas; los mayores solo muestran los primeros 64 KB en bruto.
**Copiar valor** copia el valor en bruto, hasta 16 MB.

### Vista de tabla y exportación a CSV

Seleccione un array y pulse **Ver como tabla** en el panel de detalles o `Ctrl+T`: cada elemento pasa a ser
una fila y la tabla sustituye al árbol.
- Las **columnas** son las claves de los primeros 1000 elementos, en orden de aparición; los objetos anidados se
  convierten en columnas como `addr.city` (hasta 4 niveles) y los subarrays quedan en una celda (`["a","b"]`).
  Los elementos que no son objetos van a la columna `(valor)`. Las claves que solo aparecen después de los
  primeros 1000 elementos no tienen columna; la tabla lo indica.
- Desplácese con la rueda, la barra de desplazamiento derecha (se puede arrastrar a cualquier punto, incluso
  con decenas de millones de elementos) o `↑` `↓` `RePág` `AvPág` `Inicio` `Fin`. Haga clic en una fila para
  ver el elemento en el panel de detalles; **Volver al árbol** (`Ctrl+T`) lo deja seleccionado en el árbol.
- **Exportar CSV…** escribe todo el array en un archivo `.csv` en segundo plano (con progreso, cancelable):
  UTF-8 con BOM para que Excel lo abra directamente, separado por comas. Las cadenas se escriben decodificadas,
  `null` y las claves ausentes quedan como celdas vacías, los números se escriben tal cual. Excel solo abre las
  primeras 1 048 575 filas de datos; el archivo lo contiene todo. Ojo: Excel convierte las cadenas formadas solo
  por dígitos (`00123` → `123`) al abrir un CSV directamente; para conservar los ceros a la izquierda use
  **Datos → Desde el texto/CSV** y defina esa columna como Texto.

### Estadísticas de campos

Seleccione un array y pulse **Estadísticas** (panel de detalles, cabecera de la tabla o **Herramientas →
Estadísticas de campos del array**): se recorre **todo** el array en segundo plano (con progreso, cancelable) y
el resultado aparece en un panel inferior, con una fila por campo (columnas aplanadas como en la tabla):
- **Presente / Ausente / Null**: número de elementos que tienen el campo, que no lo tienen o con valor `null`.
- **Tipos**: proporción de cada tipo de valor; los campos que mezclan tipos (p. ej. números y cadenas) se
  resaltan.
- **Mín. / Máx.** de los números, **Longitud** (en caracteres) mínima–máxima de las cadenas.
- **Valores distintos** y los 5 valores **más frecuentes** con su recuento. Cada campo guarda como máximo 256
  contadores (RAM acotada sea cual sea el tamaño del array): un campo con más de 256 valores distintos muestra
  `> 256` y las frecuencias son cotas inferiores (`≈`).

**Copiar tabla** copia en formato TSV, listo para pegar en Excel.

### Validación, exportación compacta y con formato

Para abrir los archivos rápido, el indexador solo comprueba la estructura de corchetes, así que un archivo con
un pequeño error como `[1,,2]` se abre igualmente. **Herramientas → Validar estructura JSON** (`F7`) comprueba
todo el archivo según la RFC 8259: corchetes, comas, dos puntos, nombres de clave entre comillas, cadenas
(caracteres de control, escapes, UTF-8), números (`01`, `1.`, `1e` no son válidos) y `true`/`false`/`null`.

Si hay un error, la ventana **Error de estructura JSON** muestra el mensaje, la línea, la columna, el offset y
el texto alrededor con un `^` bajo el punto exacto; el árbol salta al nodo que contiene el error (**Ir al
error** para volver). Los errores habituales tienen consejos propios: coma sobrante, clave sin comillas,
comillas simples, comentarios `//`, `NaN`/`Infinity`. Los archivos demasiado dañados para abrirse también
muestran esta ventana.

**Exportar compacto / con formato** valida y escribe el nuevo archivo en una sola pasada. La salida se escribe
en `<nombre>.part` y se renombra al terminar, así que un JSON no válido, una cancelación o un disco lleno nunca
dejan un archivo a medias. No se permite sobrescribir el archivo abierto.

### Edición y guardado

Seleccione un nodo del árbol y use **Editar / Renombrar clave / Insertar después / Añadir / Eliminar** en el
panel derecho, el menú **Editar** o los atajos (`F2`, `Insert`, `Supr`).

- El cuadro de edición valida mientras escribe: si hay un error, muestra la línea y la columna y desactiva
  **Aplicar**, de modo que los datos siempre siguen siendo JSON válido. `Ctrl+Intro` aplica, `Esc` cancela.
- Las cadenas se editan como **texto sin formato**: escriba `Juan "A"` y el programa añade las comillas y los
  escapes. Desmarque «Texto sin formato» para escribir JSON (números, `true`, `null`, arrays, objetos…).
- Solo cambia la parte editada: la sangría, el orden de las claves y la escritura de los números del resto se
  mantienen; los elementos nuevos copian los espacios de sus vecinos. Al eliminar un elemento se quita la coma
  sobrante.
- Los cambios solo están en la RAM. El título de la ventana muestra `●` mientras haya cambios sin guardar;
  `Ctrl+Z` / `Ctrl+Y` deshacen / rehacen sin límite. Al cerrar la ventana o abrir otro archivo con cambios sin
  guardar se pregunta **Guardar / No guardar / Cancelar**.
- **Guardar** (`Ctrl+S`) sobrescribe el archivo abierto, **Guardar como…** (`Ctrl+Mayús+S`) escribe otro. La
  escritura pasa por un archivo temporal antes de sustituir el anterior, así que un fallo a mitad (disco
  lleno…) nunca daña el original. Se conserva el BOM UTF-8 del archivo original.
- Tras cada edición, el programa vuelve a indexar los datos en segundo plano, mantiene los nodos expandidos y
  selecciona el punto editado: instantáneo en archivos pequeños, ~0,7 s con 256 MiB, ~2,6 s con 1 GiB.
- Los valores de más de 1 MB no se pueden editar en el cuadro (sí eliminar).

### Comprimir en .zip

**Herramientas → Comprimir en .zip** comprime el archivo abierto en un `.zip` junto a él, con el mismo nombre y
otra extensión: `Informe T12.json` → `Informe T12.zip` (las demás extensiones reciben `.zip` al final:
`a.txt` → `a.txt.zip`). Si el `.zip` ya existe, se pide confirmación antes de sobrescribirlo. Los cambios sin
guardar deben guardarse antes.

- El archivo comprimido contiene exactamente el original: mismo nombre (incluidos los acentos), mismos bytes
  (incluido el BOM), misma fecha de modificación. También se puede comprimir un JSON no válido.
- Nivel Deflate máximo (9), ZIP estándar: se abre con el Explorador de Windows, 7-Zip, WinRAR, `unzip`. Los
  archivos de 4 GB o más usan Zip64 automáticamente.
- La compresión se ejecuta en paralelo en todos los núcleos: un JSON de 1 GiB queda en ~137 MiB (13 %) en
  ~5 s, unas 4 veces más rápido que `zip -9` con solo un ~2 % más de tamaño.

## Línea de comandos

El mismo ejecutable `c16an-json-viewer`, con un comando como primer argumento. El binario `jv-cli` acepta los
mismos comandos. Los mensajes se muestran en vietnamita.

```bash
# Generar datos de prueba: wide = array muy ancho; deep = muy anidado; mixed = mezcla,
# con una cadena de 100 MB, una cadena anidada 100 000 niveles y texto vietnamita
c16an-json-viewer gen data.json --size-mb 1024 --shape mixed

# Indexar y mostrar estadísticas: tamaño, número de contenedores, tiempo, MB/s, RAM del índice
c16an-json-viewer index data.json

# Validación JSON estricta; si hay error muestra línea, columna y punto exacto, código de salida 1
c16an-json-viewer check data.json

# Compacto / con formato: con -o escribe un archivo (de forma segura, vía archivo temporal), si no a stdout
c16an-json-viewer compact data.json -o data.min.json
c16an-json-viewer pretty data.json -o data.pretty.json            # sangría de 2 espacios
c16an-json-viewer pretty data.json --indent 4 > data.pretty.json
c16an-json-viewer pretty data.json --tab -o data.pretty.json

# Comprimir en .zip junto al original (data.json → data.zip), conservando el nombre; -o para otra ubicación
c16an-json-viewer zip data.json
c16an-json-viewer zip data.json -o D:\out\data.zip

# Buscar todo: una línea TSV por resultado «línea<TAB>ruta<TAB>vista previa»; resumen en stderr
c16an-json-viewer find data.json KH0001                  # contiene el texto
c16an-json-viewer find data.json '"KH0001"' --limit 100  # coincidencia exacta, como máximo 100 resultados
c16an-json-viewer find -i data.json 'hà nội'             # sin distinguir mayúsculas
c16an-json-viewer find -i -a data.json 'ha noi'          # y sin acentos (coincide con "Hà Nội", NFC y NFD)

# Exportar un array a CSV (UTF-8 con BOM, se abre directamente en Excel); por defecto data.csv junto al original
c16an-json-viewer csv data.json '$.items'
c16an-json-viewer csv data.json '$' -o D:\out\tabla.csv     # array en la raíz

# Estadísticas de campos de un array: tabla TSV en stdout, resumen en stderr
c16an-json-viewer stats data.json '$.items' > stats.tsv

# Mostrar el valor en bruto de un JSONPath (las rutas copiadas de la interfaz funcionan tal cual)
c16an-json-viewer get data.json '$.data[60000006].k'
c16an-json-viewer get data.json "\$.meta['ghi_chú']"
```

Ejemplo de error de `check` (salida en vietnamita: «JSON no válido en el offset 96: los números no deben tener
ceros a la izquierda»):

```text
Lỗi: JSON không hợp lệ tại offset 96: số không được có chữ số 0 thừa ở đầu
  tại dòng 4, cột 29 (offset 96)
  │     {"mã": "KH02", "số dư": 01}
  │                             ^
```

Si hay un error, el programa muestra el mensaje con la línea, la columna y el offset (si se conocen) y devuelve
un código de salida distinto de cero. Para abrir la interfaz con un archivo que se llama como un comando (p. ej.
un archivo llamado `get`), indique la carpeta: `./get`.

Sintaxis de rutas: `$`, `.clave` (identificador ASCII), `['clave cualquiera']` (escapar `\'` y `\\`),
`[índice]`. La interfaz siempre genera rutas con la forma `$.a['x y'][3]`.

## Rendimiento (resumen, detalles en `BENCHMARK.md`)

| Criterio | Resultado |
|---|---|
| Indexación de un solo hilo (caché caliente), 1 GB y 5 GB, 3 formas | 525–679 MiB/s |
| Abrir un archivo de 1 GB hasta ver la raíz | 1,05–1,23 s |
| Expandir un array de 50 millones de elementos: primera vez / después | 646 ms / < 0,1 ms |
| Buscar en 1 GB y revelar (puntos de control en segundo plano) | 120 ms + 0,9 s en segundo plano; la interfaz solo emplea 54 ms |
| Un fotograma con > 1 millón de filas visibles | ~8 ms (build de depuración) |
| Validación estricta (`check`), 1 GiB | 2,8–3,4 s (300–380 MiB/s) |
| Compacto 1 GiB / con formato 256 MiB | 4,1 s / 1,2–1,4 s |
| `.zip` de 1 GiB (Deflate 9, 4 núcleos) | 5,3 s, 13,4 % del original |
| Aplicar una edición / guardar, archivo de 1 GiB | ~2,6 s / ~0,5 s |
| Exportar a CSV 2 millones de objetos (251 MiB) / 71,5 millones de elementos (924 MiB) | 3,0 s / 12,6–13,8 s |
| Estadísticas de campos de esos dos arrays | 2,9 s / 11,8 s |

## Limitaciones conocidas

- **No modifique el archivo mientras está abierto.** El archivo se mapea con `mmap`. Si otro proceso lo
  modifica o lo trunca mientras se visualiza, los datos mostrados pueden ser incorrectos e incluso el proceso
  puede recibir `SIGBUS`. Es el único motivo de un `unsafe` en el código (`crates/jv-core/src/source.rs`, con
  un comentario `// SAFETY:`).
- **El índice no comprueba toda la gramática JSON**, por velocidad. Por ejemplo `{"a" 1}` se indexa igualmente.
  Los errores de estructura (corchetes desparejados, cadenas sin cerrar, datos sobrantes) se notifican con su
  offset. Los errores de sintaxis locales los notifica el Navigator al expandir el nodo que los contiene. Use
  **Herramientas → Validar estructura JSON** (`F7`) o el comando `check` para una comprobación completa.
- **RAM del índice = 32 bytes × número de contenedores.** Un JSON denso en contenedores puede necesitar un
  índice grande; p. ej. 5 GB de datos `deep` necesitan ~5 GB de RAM de índice. Los arrays de números o cadenas
  ocupan muy poco.
- **La primera vez que se abre una página profunda de un array grande** se recorre todo el contenedor una vez
  para crear los puntos de control, unos 0,6–0,9 s para 50–70 millones de elementos. El resultado queda en
  caché.
- **La búsqueda** abarca claves y valores. No distinguir mayúsculas solo agrupa pares mayúscula/minúscula con
  la misma longitud UTF-8 (suficiente para el vietnamita y las letras latinas habituales); unos pocos
  caracteres raros como `ẞ`, `İ` y el signo Kelvin `K` solo coinciden tal como se escriben. Ignorar acentos
  solo se aplica a las letras vietnamitas (`ä`, `ç`, `ñ` se mantienen) y a dos signos separados como máximo por
  letra. La búsqueda normal compara los bytes en bruto tal como están escapados en el archivo (p. ej. `\"`), no
  la cadena decodificada. La búsqueda exacta (`"…"`) escapa automáticamente `"` y `\` en la consulta, pero una
  cadena escrita como `\u00e9` en lugar de `é` en el archivo no coincidirá.
- **Claves duplicadas en un objeto**: cada clave aparece en su propia fila; `get` y JSONPath toman la primera.
  Renombrar claves o insertar elementos no comprueba duplicados.
- **Editar archivos grandes consume RAM**: la primera edición copia todos los datos en la RAM (~1 GB más para un
  archivo de 1 GB, temporalmente ~2 GB al aplicar). Cada edición vuelve a indexar todo (~2,6 s con 1 GiB).
- **El vietnamita descompuesto (NFD)**, es decir, letra + signos separados (habitual en archivos creados en
  macOS), puede mostrar ^, ˘ y el gancho de ơ/ư mal colocados: Roboto no tiene esos signos combinantes. Los
  datos no cambian; la forma precompuesta habitual (NFC) se muestra bien.
- **La fuente CJK es un subconjunto** con solo los caracteres de la interfaz, así que el chino, japonés o
  coreano *dentro de los datos JSON* puede verse como cuadros. Los datos no cambian.
- **Solo UTF-8.** El UTF-8 no válido en las cadenas se muestra con pérdidas (`�`) sin impedir la visualización;
  el comando de validación lo notifica como error.
- **Dar formato a archivos muy anidados los hace crecer**: cada línea se sangra según su profundidad, así que
  una cadena anidada 100 000 niveles produce ~20 GB de sangría. Los datos habituales (unas decenas de niveles)
  crecen alrededor de 1,5×.
- **La validación es gramatical, no semántica**: números muy grandes como `1e999` son válidos (sin límite de
  `f64`); un `\uD800` aislado es gramaticalmente válido y no se notifica. Compacto/con formato conservan la
  escritura original (`1.50` sigue siendo `1.50`, `\u00e9` no se convierte en `é`).
- La indexación es de un solo hilo y sin SIMD. Posibles mejoras: escaneo SIMD e indexación en paralelo.

## Criterios de aceptación

- [x] Abrir un archivo de 1 GB y ver la raíz en < 3 s (medido 1,05–1,23 s); la interfaz nunca se bloquea porque
      la indexación va en segundo plano.
- [x] Indexación de un solo hilo ≥ 500 MB/s con caché caliente (medido 525–679 MiB/s).
- [x] Expandir un array de 50 millones de elementos en < 1 s la primera vez (646 ms), al instante después.
- [x] Desplazamiento fluido con > 1 millón de filas visibles (prueba `million_visible_rows_render_only_viewport`).
- [x] La búsqueda encuentra y expande hasta el nodo correcto (pruebas sin pantalla y comprobación manual con 1 GB).
- [x] Copiar ruta produce un JSONPath válido para `get` (prueba `get_roundtrip` en todos los nodos).
- [x] Todos los casos límite de la especificación tienen prueba y pasan; proptest Navigator ↔ serde_json con
      1000 casos.
- [x] La validación coincide con `serde_json` en 281 769 muestras JSON aleatorias casi válidas / rotas
      (0 diferencias); compacto y con formato conservan los valores.
- [x] Clippy y fmt sin avisos; el README cubre compilación, uso y limitaciones conocidas.

## Desarrollo y publicación

- Cada push a `main` o pull request ejecuta `cargo fmt --check`, `clippy` y `cargo test` en Linux y Windows con
  GitHub Actions (`.github/workflows/ci.yml`).
- Publicación: cree una etiqueta como `v0.4.0` y súbala (`git tag v0.4.0 && git push origin v0.4.0`). El
  workflow `release.yml` compila la versión de Windows, mete solo el exe en un zip y lo adjunta a la página
  Releases. Las guías rápidas están en `assets/guide/*.txt` y se integran al compilar.

## Apoyar al autor

Si c16an JSON Viewer le resulta útil, invite un café ☕ al autor por MoMo:
**[me.momo.vn/1WfbFntmimCvCvtR](https://me.momo.vn/1WfbFntmimCvCvtR)** — o en la aplicación, menú
**Ayuda → Invitar un café al autor**.

## Licencia

MIT — vea [`LICENSE`](LICENSE).

Fuentes integradas en la aplicación: Roboto y Roboto Mono (© The Roboto Project Authors) y un subconjunto de
Noto Sans CJK SC (© Adobe), con licencia SIL Open Font License 1.1 — vea
[`assets/fonts/OFL.txt`](assets/fonts/OFL.txt) y
[`assets/fonts/OFL-NotoSansCJK.txt`](assets/fonts/OFL-NotoSansCJK.txt) (los textos completos también están en
la aplicación: **Ayuda → Licencias**).
