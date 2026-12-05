import { act, fireEvent, screen, within } from '@testing-library/react';

const COLUMNS = ['Draft', 'Working', 'Needs me', 'Stopped', 'Ended'];

/**
 * The button of a card in the space on screen. While a card is open the space shows one column
 * at a time (issue #26), so when the card is not in it the column switch is used to reach it.
 */
export async function cardButton(title: string): Promise<HTMLElement> {
  const name = new RegExp(`^${title.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')},`);
  const here = screen.queryByRole('button', { name });
  if (here) return here;
  const switcher = screen.queryByRole('navigation', { name: 'Columns' });
  if (switcher === null) return screen.findByRole('button', { name });
  for (const column of COLUMNS) {
    fireEvent.click(within(switcher).getByRole('button', { name: new RegExp(`^${column}`) }));
    const card = screen.queryByRole('button', { name });
    if (card) return card;
  }
  throw new Error(`no card ${title}`);
}

/**
 * Opens the card and returns its drawer, once the drawer has read the card's detail: the drawer
 * shows at once and fills in when `card_get` answers, so a test that reads the detail right away
 * would race it.
 */
export async function openCardByTitle(title: string): Promise<HTMLElement> {
  fireEvent.click(await cardButton(title));
  const drawer = await screen.findByRole('complementary', { name: `Card ${title}` });
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
  return drawer;
}
