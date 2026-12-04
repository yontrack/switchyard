import { WebLinksAddon } from '@xterm/addon-web-links';
import type { ILinkHandler, ITerminalAddon } from '@xterm/xterm';

/**
 * Only `https://` and `http://` URLs with no whitespace or control character are opened, as in
 * the core's `url_open` (commands.md section 4.1). The core checks again.
 */
export function isOpenableUrl(url: string): boolean {
  const rest = url.startsWith('https://')
    ? url.slice(8)
    : url.startsWith('http://')
      ? url.slice(7)
      : null;
  // eslint-disable-next-line no-control-regex
  return rest !== null && rest.length > 0 && !/[\s\u0000-\u001f\u007f-\u009f]/u.test(url);
}

/**
 * What makes the links of a terminal clickable (issue #21): `linkHandler`, for the terminal's
 * options, handles OSC 8 hyperlinks; `addon`, to load, finds plain URLs in the output. A link
 * opens on Cmd+click, the macOS terminal convention, so a plain click still places the cursor
 * or starts a selection. `open` hands the URL to the core: xterm's default would try a webview
 * window, which never reaches the browser.
 */
export function terminalLinks(open: (url: string) => void): {
  linkHandler: ILinkHandler;
  addon: ITerminalAddon;
} {
  const activate = (event: MouseEvent, uri: string) => {
    if (!event.metaKey || !isOpenableUrl(uri)) return;
    event.preventDefault();
    open(uri);
  };
  return {
    linkHandler: { activate, allowNonHttpProtocols: false },
    addon: new WebLinksAddon(activate),
  };
}
