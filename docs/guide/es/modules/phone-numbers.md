# Números de teléfono (módulo)

[English](../../modules/phone-numbers.md) · Español

Revisa los números de teléfono, móvil, fax y WhatsApp según el país
donde está cada lugar. Activa el módulo en **Ajustes → Módulos**. Solo
añade comprobaciones al validador: sus avisos aparecen en la pestaña
**Problemas** como cualquier otro y bajo el campo del número en el panel
de propiedades, y cada corrección espera a que hagas clic en ella.

![Una cafetería seleccionada con avisos de teléfono en la pestaña Problemas y bajo los campos Teléfono y Teléfono móvil con correcciones en un clic](../images/phone-numbers.jpg)

Las comprobaciones leen `phone`, `contact:phone`, `mobile`,
`contact:mobile`, `phone:mobile`, `fax`, `contact:fax` y
`contact:whatsapp`:

- **Número de teléfono no válido**: un número que no puede existir en
  ese país (demasiado corto, de un rango sin uso).
- **Números de teléfono no separados por ;**: números unidos con `,`,
  `/` o palabras como "o". La corrección pone `;` entre ellos.
- **Número que no es de móvil en una clave de móvil**: un fijo o un
  número gratuito en `mobile`. La corrección lo pasa a `phone`.
- **Mismo número de teléfono dos veces**: en `phone` y `contact:phone`,
  o dos veces en la misma clave. La corrección lo deja en la clave más
  usada.
- **Número de teléfono en una clave numerada**: `phone_2`, `phone:1` y
  similares. La corrección pasa el número a `phone`.
- **Número de teléfono escrito de forma poco habitual**: un número
  válido sin su código de país, con paréntesis o puntos, o con la
  extensión escrita de otra manera. La corrección lo escribe como
  recomiendan la wiki de OSM y los mapeadores de cada país
  (`+34 912 34 56 78`, `+52 55 1234 5678`, los números gratuitos en
  formato nacional donde es costumbre). Viene desactivada porque
  encuentra muchos: actívala en **Ajustes → Validación**.

> [!TIP]
> Los espacios entre las cifras nunca son un problema. Las extensiones
> pueden escribirse `+52 55 1234 5678 ext. 12` o `x12`, y en Alemania y
> Austria `+49 30 1234567-89`.

Sin el módulo, el pack **Mapache** detecta igualmente lo que no depende
del país: números unidos con comas o con palabras como "o" (su
corrección los separa con `;`) y un correo o una web en una clave de
teléfono. Con el módulo activado, lo dicen sus propias comprobaciones.

Las reglas vienen de [phone-report](https://github.com/confusedbuffalo/phone-report),
los informes de números de teléfono por corregir en muchos países.
