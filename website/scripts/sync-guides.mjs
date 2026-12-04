import { readFileSync, writeFileSync, mkdirSync, copyFileSync } from 'node:fs';
import { posix } from 'node:path';

const repository = 'https://github.com/JuanFontes/dutop/blob/main/';
const guides = [
  {
    source: 'cache',
    slug: 'cache',
    title: 'Cache & refresh',
    section: 'Usage',
    description:
      'Reuse saved scans, explore their subfolders and choose when to refresh the filesystem.',
  },
  {
    source: 'windows',
    slug: 'windows',
    title: 'Windows desktop',
    section: 'Getting started',
    description:
      'Choose a root folder, expand the largest folders and inspect their files in the native Windows preview.',
  },
];
mkdirSync('src/pages/documentation', { recursive: true });
mkdirSync('public/images', { recursive: true });
for (const guide of guides) {
  const source = readFileSync(`../documentation/${guide.source}.md`, 'utf8');
  const body = source
    .replace(/^# [^\n]*\n/, '')
    .replace(/(!?)\[([^\]]*)\]\(([^)]+)\)/g, (match, image, label, target) => {
      if (/^(https?:|#)/.test(target)) return match;
      const url =
        image && target.startsWith('images/')
          ? `/dutop/${target}`
          : repository + posix.normalize(`documentation/${target}`);
      return `${image}[${label}](${url})`;
    });
  const frontmatter = Object.entries({
    layout: '../../layouts/Doc.astro',
    title: guide.title,
    description: guide.description,
    slug: guide.slug,
    section: guide.section,
  })
    .map(([key, value]) => `${key}: ${JSON.stringify(value)}`)
    .join('\n');
  writeFileSync(
    `src/pages/documentation/${guide.slug}.md`,
    `---\n${frontmatter}\n---\n${body}`,
  );
}
// Only these reviewed public images are included in the deployment.
for (const name of ['dutop-preview.png', 'dutop-windows.png']) {
  copyFileSync(`../documentation/images/${name}`, `public/images/${name}`);
}
copyFileSync('../documentation/images/dutop-preview.png', 'public/social.png');
writeFileSync(
  'public/favicon.svg',
  readFileSync(
    'node_modules/@tabler/icons/icons/outline/chart-bar.svg',
    'utf8',
  ).replaceAll('currentColor', '#e5b67d'),
);
console.log('Synchronized two public guides and application screenshots.');
