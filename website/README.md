# dutop website

The static website at <https://juanfontes.github.io/dutop/> uses Astro, Inter,
JetBrains Mono and Tabler Icons. Its layouts and interactions are adapted from
the same author's [Curlimp website](https://juanfontes.github.io/curlimp/).
It has no server runtime and does not change any native package dependencies.

## Develop

With Node 24 and Python 3 installed, run inside `website/`:

```sh
npm ci
npm run dev
```

Open the `/dutop/` URL printed by Astro. Preview a production build with
`npm run build` followed by `npm run preview`.

## Content and assets

- `src/pages/index.astro`: home page.
- `src/pages/documentation/`: public website guides.
- `src/layouts/`, `src/components/`, `src/styles/`: shared presentation.
- `src/scripts/interactions.ts`: copying commands, keyboard-accessible tabs and mobile navigation.
- `src/lib/site.ts`: routes, navigation and release links.
- `scripts/sync-guides.mjs`: imports only the approved public cache/Windows guides
  and two application screenshots from `../documentation/`. Generated files are ignored.

Edit `documentation/cache.md` and `documentation/windows.md` at the repository
root to update those two guides. Other site pages are authored directly here.
Keep examples consistent with `dutop --help`. Do not add internal planning,
private notes or user data to the site output.

## Validate

```sh
npm run format:check
npm run build
npm run check
```

The checker examines the generated HTML, local links and fragments, assets,
page metadata, image alternatives and sitemap coverage. Also check the changed
pages in a browser at desktop and narrow widths. Use `npm run format` to format
authored sources; generated guides are excluded.

## Deployment

`.github/workflows/pages.yml` runs for changes to website sources, public
guide/image inputs, `Cargo.toml` and the workflow itself. Ready PRs check formatting;
Dependabot PRs also build and validate the generated pages. It deploys only from
main, a published release event or a manual dispatch on main. It reads the latest published stable
release for versioned download links. Local builds default to the root Cargo
version; set `DUTOP_RELEASE_VERSION` to preview another published stable version.

GitHub Pages must use the **GitHub Actions** source. The workflow uploads only
`website/dist` as a temporary Pages artifact. Native application artifacts remain
exclusive to the release workflow. PRs never upload Pages artifacts or deploy.
Draft PRs skip all CI jobs.

`public/THIRD-PARTY-NOTICES.txt` retains the fonts' and icons' license notices.
