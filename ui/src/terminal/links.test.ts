import { Terminal, type ILink } from '@xterm/xterm';
import { describe, expect, it } from 'vitest';
import { MockCore } from '../core/mock';
import { terminalLinks } from './links';

// jsdom has no matchMedia; xterm reads it on open.
window.matchMedia ??= ((query: string) => ({
  matches: false,
  media: query,
  onchange: null,
  addListener: () => undefined,
  removeListener: () => undefined,
  addEventListener: () => undefined,
  removeEventListener: () => undefined,
  dispatchEvent: () => false,
})) as unknown as typeof window.matchMedia;

interface LinkProviderLike {
  provideLinks(y: number, callback: (links: ILink[] | undefined) => void): void;
}

/** Every link xterm's providers offer on line `y` (1-based), as the mouse would find them. */
async function linksOn(term: Terminal, y: number): Promise<ILink[]> {
  // The link provider service is internal: xterm has no public way to list the links on a line.
  const core = (
    term as unknown as { _core: { _linkProviderService: { linkProviders: LinkProviderLike[] } } }
  )._core;
  const lists = await Promise.all(
    core._linkProviderService.linkProviders.map(
      (p) => new Promise<ILink[]>((resolve) => p.provideLinks(y, (l) => resolve(l ?? []))),
    ),
  );
  return lists.flat();
}

function setup() {
  const opened: string[] = [];
  // As TerminalView builds it.
  const links = terminalLinks((url) => opened.push(url));
  const term = new Terminal({ cols: 80, rows: 5, linkHandler: links.linkHandler });
  term.loadAddon(links.addon);
  term.open(document.createElement('div'));
  const write = (s: string) => new Promise<void>((resolve) => term.write(s, resolve));
  return { term, opened, write };
}

const cmdClick = () => new MouseEvent('click', { metaKey: true });

describe('links in the terminal (issue #21)', () => {
  it('opens a plain URL on Cmd+click', async () => {
    const { term, opened, write } = setup();
    await write('Local: http://localhost:3000/ and see https://example.com/x.');
    const links = await linksOn(term, 1);
    expect(links.map((l) => l.text)).toEqual(['http://localhost:3000/', 'https://example.com/x']);
    links[1]?.activate(cmdClick(), links[1].text);
    expect(opened).toEqual(['https://example.com/x']);
  });

  it('opens an OSC 8 hyperlink on Cmd+click, without the browser dialog', async () => {
    const { term, opened, write } = setup();
    await write('\x1b]8;;https://example.com/y\x07label\x1b]8;;\x07');
    const links = await linksOn(term, 1);
    expect(links.map((l) => l.text)).toEqual(['https://example.com/y']);
    links[0]?.activate(cmdClick(), links[0].text);
    expect(opened).toEqual(['https://example.com/y']);
  });

  it('ignores a click without Cmd, so selecting text never opens anything', async () => {
    const { term, opened, write } = setup();
    await write('https://example.com/z');
    const [link] = await linksOn(term, 1);
    link?.activate(new MouseEvent('click'), link.text);
    expect(opened).toEqual([]);
  });

  it('never opens an OSC 8 link to anything but a web URL', async () => {
    const { term, opened, write } = setup();
    await write(
      '\x1b]8;;file:///etc/passwd\x07a\x1b]8;;\x07 \x1b]8;;javascript:alert(1)\x07b\x1b]8;;\x07',
    );
    for (const link of await linksOn(term, 1)) link.activate(cmdClick(), link.text);
    expect(opened).toEqual([]);
  });
});

describe('url_open in the mock core (commands.md 4.1)', () => {
  it('records web URLs and refuses the rest', async () => {
    const core = new MockCore();
    await core.urlOpen({ url: 'https://example.com/a' });
    await core.urlOpen({ url: 'http://localhost:3000/' });
    for (const url of [
      '',
      'https://',
      'file:///etc/passwd',
      'javascript:alert(1)',
      'https://x y',
    ]) {
      await expect(core.urlOpen({ url })).rejects.toMatchObject({ code: 'invalidArgument' });
    }
    expect(core.openedUrls).toEqual(['https://example.com/a', 'http://localhost:3000/']);
  });
});
