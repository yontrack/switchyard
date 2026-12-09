import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import type { Board } from '../core/types';
import { spaceColor } from '../domain/spaces';
import { SpaceIconSettings } from './SpaceIconSettings';

const board: Board = {
  id: '0190a0b0-0000-7000-8000-000000000001',
  name: 'Switchyard',
  position: 0,
  archivedAt: null,
  createdAt: 0,
  updatedAt: 0,
  cardCount: 0,
  repositories: [],
  claudeProfileId: null,
  instructions: { text: '', source: null },
  ignoreGlobalInstructions: false,
  iconText: null,
  iconColor: null,
};

const preview = () => document.querySelector('.space-icon-settings__preview .monogram');

describe('SpaceIconSettings', () => {
  it('shows the derived icon, and sets custom letters on Enter with the colour unchanged', async () => {
    const onSet = vi.fn().mockResolvedValue(null);
    render(<SpaceIconSettings board={board} onSet={onSet} />);
    expect(preview()).toHaveTextContent('Sw');
    const input = screen.getByLabelText('Letters');
    expect(input).toHaveAttribute('placeholder', 'Sw');
    expect(screen.getByLabelText('Icon colour')).toHaveValue(spaceColor(board.id));
    expect(screen.getByRole('button', { name: 'Reset' })).toBeDisabled();

    fireEvent.change(input, { target: { value: 'SY' } });
    expect(preview()).toHaveTextContent('SY');
    fireEvent.keyDown(input, { key: 'Enter' });
    expect(onSet).toHaveBeenCalledWith('SY', null);
  });

  it('refuses three letters without calling the core', () => {
    const onSet = vi.fn().mockResolvedValue(null);
    render(<SpaceIconSettings board={board} onSet={onSet} />);
    const input = screen.getByLabelText('Letters');
    fireEvent.change(input, { target: { value: 'abc' } });
    fireEvent.blur(input);
    expect(screen.getByRole('alert')).toHaveTextContent('At most 2 characters.');
    expect(onSet).not.toHaveBeenCalled();
  });

  it('resets a custom icon to the derived one, and shows the core error', async () => {
    const onSet = vi.fn().mockResolvedValue('Board not found');
    render(
      <SpaceIconSettings board={{ ...board, iconText: 'Q', iconColor: '#1f6feb' }} onSet={onSet} />,
    );
    expect(preview()).toHaveTextContent('Q');
    fireEvent.click(screen.getByRole('button', { name: 'Reset' }));
    expect(onSet).toHaveBeenCalledWith(null, null);
    await waitFor(() => expect(screen.getByRole('alert')).toHaveTextContent('Board not found'));
  });
});
