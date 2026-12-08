// The user guide on the website (oxcar.github.io/mapache/guide/): the
// Markdown of docs/guide as it is (GitHub shows the same files), English
// at the root and Spanish in es/. Each language's sidebar is its
// README's list of pages, in that order, and the modules README's table;
// a link leaving the guide goes to the file on GitHub.
import { existsSync, readFileSync, symlinkSync } from "node:fs";
import { dirname, posix, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { defineConfig, type DefaultTheme } from "vitepress";

const here = dirname(fileURLToPath(import.meta.url));
const repo = resolve(here, "../../..");
// The guide through a link here (src, made when missing; out of git):
// VitePress takes the pages' folder as Vite's root, and from docs/guide
// Vue isn't found, from here it is (the link kept as it is).
const guide = resolve(here, "../src");
if (!existsSync(guide)) symlinkSync(relative(dirname(guide), resolve(repo, "docs/guide")), guide, "dir");
const github = "https://github.com/oxcar/mapache/blob/main/";
const home = "https://oxcar.github.io/mapache/";

/** Where a link in `file` goes: a page of the guide (its path in it), or
 *  a file outside it (its address on GitHub). */
function target(file: string, href: string): { page: string } | { out: string } {
  const [path, hash] = href.split("#");
  const to = resolve(dirname(file), path);
  const inGuide = relative(guide, to);
  if (inGuide.startsWith("..")) {
    return { out: github + posix.join("docs/guide", inGuide) + (hash ? "#" + hash : "") };
  }
  return { page: inGuide };
}

/** A language's pages in its README's order: the links of its list, the
 *  modules README's in a group of their own. Links to the other language
 *  are left out. */
function sidebar(dir: string): DefaultTheme.SidebarItem[] {
  const links = (file: string) =>
    [...readFileSync(file, "utf8").matchAll(/\[([^\]]+)\]\(([^)#]+\.md)\)/g)].map(([, text, href]) => ({
      text: text.replace(/\s+/g, " "),
      to: target(file, href),
    }));
  const mine = (page: string) => (dir === "" ? !page.startsWith("es/") : page.startsWith(dir));
  const link = (page: string) => "/" + page.replace(/(^|\/)README\.md$/, "$1").replace(/\.md$/, "");
  const items = (file: string): DefaultTheme.SidebarItem[] =>
    links(file).flatMap(({ text, to }) => {
      if ("out" in to) return [{ text, link: to.out }];
      if (!mine(to.page)) return [];
      if (to.page.endsWith("modules/README.md")) {
        return [{ text, link: link(to.page), collapsed: true, items: items(resolve(guide, to.page)) }];
      }
      return [{ text, link: link(to.page) }];
    });
  return items(resolve(guide, dir, "README.md"));
}

/** Anchors as GitHub makes them (accents kept), so a link to a section
 *  works in both places. */
const slugify = (s: string) =>
  s.trim().toLowerCase().replace(/[^\p{L}\p{M}\p{N}\s_-]/gu, "").replace(/\s/g, "-");

const readmes = ["", "es/", "modules/", "es/modules/"];

export default defineConfig({
  srcDir: guide,
  base: "/mapache/guide/",
  title: "Mapache",
  titleTemplate: ":title · Mapache",
  cleanUrls: true,
  // The guide's READMEs are its folders' pages.
  rewrites: Object.fromEntries(readmes.map((d) => [d + "README.md", d + "index.md"])),
  head: [["link", { rel: "icon", href: "/mapache/guide/mapache_logo_round.png" }]],
  vite: {
    publicDir: resolve(repo, "logo"),
    resolve: { preserveSymlinks: true },
  },
  markdown: {
    anchor: { slugify },
    config(md) {
      // A link leaving the guide goes to GitHub; a README is its folder's
      // page.
      const open = md.renderer.rules.link_open!;
      md.renderer.rules.link_open = (tokens, i, options, env, self) => {
        const href = tokens[i].attrGet("href");
        if (href && !/^([a-z]+:|#|\/)/i.test(href)) {
          const to = target(env.path, href);
          if ("out" in to) tokens[i].attrSet("href", to.out);
          else tokens[i].attrSet("href", href.replace(/(^|\/)README\.md(#|$)/, "$1index.md$2"));
        }
        return open(tokens, i, options, env, self);
      };
      // A page's "English · Español" line (for GitHub) goes: the site has
      // its language menu.
      md.core.ruler.push("no_language_line", (state) => {
        const t = state.tokens;
        const i = t.findIndex((x) => x.type === "paragraph_open") + 1;
        if (i > 0 && /^\[?English(\]\([^)]*\))? · \[?Español(\]\([^)]*\))?$/.test(t[i].content)) {
          t.splice(i - 1, 3);
        }
      });
      // Inline code as written: `{{bbox}}` isn't Vue's to fill in (code
      // blocks already are).
      const code = md.renderer.rules.code_inline!;
      md.renderer.rules.code_inline = (tokens, i, options, env, self) =>
        code(tokens, i, options, env, self).replace(/^<code/, "<code v-pre");
    },
  },
  themeConfig: {
    logo: "/mapache_logo_round.png",
    logoLink: home,
    socialLinks: [{ icon: "github", link: "https://github.com/oxcar/mapache" }],
    search: {
      provider: "local",
      options: {
        locales: {
          es: {
            translations: {
              button: { buttonText: "Buscar", buttonAriaLabel: "Buscar" },
              modal: {
                noResultsText: "Nada para",
                resetButtonTitle: "Borrar",
                footer: { selectText: "abrir", navigateText: "moverse", closeText: "cerrar" },
              },
            },
          },
        },
      },
    },
  },
  locales: {
    root: {
      label: "English",
      lang: "en",
      description: "The user guide of Mapache, a desktop OpenStreetMap editor.",
      themeConfig: {
        sidebar: sidebar(""),
        outline: { level: [2, 3] },
      },
    },
    es: {
      label: "Español",
      lang: "es",
      description: "La guía de usuario de Mapache, un editor de OpenStreetMap para escritorio.",
      themeConfig: {
        sidebar: sidebar("es/"),
        outline: { level: [2, 3], label: "En esta página" },
        docFooter: { prev: "Anterior", next: "Siguiente" },
        darkModeSwitchLabel: "Apariencia",
        lightModeSwitchTitle: "Cambiar a claro",
        darkModeSwitchTitle: "Cambiar a oscuro",
        sidebarMenuLabel: "Menú",
        returnToTopLabel: "Volver arriba",
        langMenuLabel: "Idioma",
        notFound: { title: "No se encontró la página", quote: "", linkText: "Volver al inicio" },
      },
    },
  },
});
