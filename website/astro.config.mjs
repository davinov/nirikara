// @ts-check
import { defineConfig } from 'astro/config'
import starlight from '@astrojs/starlight'
import starlightThemeBlack from 'starlight-theme-black'

// The GitHub Pages workflow sets these from the repository.
const site = process.env.SITE_URL
const base = process.env.BASE_PATH
// GitHub Actions sets GITHUB_REPOSITORY ("owner/name"); locally there is no link.
const repo = process.env.GITHUB_REPOSITORY && `https://github.com/${process.env.GITHUB_REPOSITORY}`

export default defineConfig({
  site,
  base,
  // The demo imports the shell's shader from the crate.
  vite: { server: { fs: { allow: ['..'] } } },
  devToolbar: { enabled: false },
  integrations: [
    starlight({
      title: 'nirikara',
      description: 'A discreet desktop shell for niri, built with GTK4 and libadwaita.',
      logo: { src: './src/assets/logo.svg' },
      favicon: '/favicon.svg',
      // The preview picture when a link is shared. It needs a full URL, known only with SITE_URL.
      head: site
        ? [
            { tag: 'meta', attrs: { property: 'og:image', content: new URL(`${base ?? ''}/og.png`.replace('//', '/'), site).href } },
            { tag: 'meta', attrs: { name: 'twitter:card', content: 'summary_large_image' } },
          ]
        : [],
      social: repo ? [{ icon: 'github', label: 'GitHub', href: repo }] : [],
      customCss: ['./src/styles/adwaita.css'],
      plugins: [
        starlightThemeBlack({
          docs: { showMarkdownActions: false },
          navLinks: [{ label: 'Home', link: '/' }, { label: 'Docs', link: '/start/install/' }],
        }),
      ],
      sidebar: [
        { label: 'Start here', items: [{ autogenerate: { directory: 'start' } }] },
        { label: 'Use', items: [{ autogenerate: { directory: 'use' } }] },
        { label: 'Plugins', items: [{ autogenerate: { directory: 'plugins' } }] },
        { label: 'Develop', items: [{ autogenerate: { directory: 'develop' } }] },
      ],
    }),
  ],
})
