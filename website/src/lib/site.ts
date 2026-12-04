import cargo from '../../../Cargo.toml?raw';

export const repository = 'https://github.com/JuanFontes/dutop';
export const origin = 'https://juanfontes.github.io';
export const base = import.meta.env.BASE_URL.replace(/\/$/, '');
export const href = (path = '') =>
  `${base}/${path.replace(/^\/+|\/+$/g, '')}${path ? '/' : ''}`;
export const absolute = (path = '') => new URL(href(path), origin).href;
// Pages builds use the published version, even if main is preparing a release.
export const version =
  process.env.DUTOP_RELEASE_VERSION ||
  cargo.match(/^version\s*=\s*"([^"]+)"/m)![1];
if (!/^\d+\.\d+\.\d+$/.test(version))
  throw new Error('Expected a stable release version');
export const release = `${repository}/releases/tag/v${version}`;
export const download = (name: string) =>
  `${repository}/releases/download/v${version}/${name}`;
export const groups = [
  { label: 'Documentation', pages: [{ slug: '', title: 'Introduction' }] },
  {
    label: 'Getting started',
    pages: [
      { slug: 'quick-start', title: 'Quick start' },
      { slug: 'installation', title: 'Installation' },
      { slug: 'windows', title: 'Windows desktop' },
    ],
  },
  {
    label: 'Usage',
    pages: [
      { slug: 'examples', title: 'Everyday examples' },
      { slug: 'reading-the-report', title: 'Read the report' },
      { slug: 'cache', title: 'Cache & refresh' },
      { slug: 'cli-reference', title: 'CLI reference' },
      { slug: 'troubleshooting', title: 'Troubleshooting' },
    ],
  },
  {
    label: 'Under the hood',
    pages: [
      { slug: 'size-accounting', title: 'How sizes work' },
      { slug: 'building', title: 'Build & contribute' },
      { slug: 'compatibility', title: 'Compatibility & limits' },
    ],
  },
];
export const pages = groups.flatMap((group) => group.pages);
export const docHref = (slug = '') =>
  href(`documentation${slug ? `/${slug}` : ''}`);
