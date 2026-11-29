import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { ALL_STATES, STATE_LABEL } from '../domain/format';
import { makeCard, makeStatus } from '../test/factories';
import type { CardNotice, Tag } from '../core/types';
import { CardFace } from './CardFace';
import { NoticeList } from './DrawerSections';
import { StateBadge } from './StateBadge';

const MIN = 60_000;

describe('StateBadge', () => {
  it.each(ALL_STATES)('renders the %s state with its label', (state) => {
    const { container } = render(<StateBadge state={state} />);
    expect(screen.getByText(STATE_LABEL[state])).toBeInTheDocument();
    expect(container.querySelector(`[data-state="${state}"]`)).not.toBeNull();
    expect(container.querySelector('.badge__icon')).toHaveAttribute('aria-hidden', 'true');
  });

  it('has the eight labels of the requirements table', () => {
    expect(ALL_STATES.map((s) => STATE_LABEL[s])).toEqual([
      'Draft',
      'Starting',
      'Running',
      'Needs permission',
      'Waiting for me',
      'Stuck',
      'Failed',
      'Ended',
    ]);
  });
});

describe('CardFace', () => {
  it('N12: names the agent on every card, Claude Code and Generic terminal alike', () => {
    const { rerender } = render(
      <CardFace card={makeCard({ agent: 'claudeCode', model: 'opus' })} tags={[]} now={0} />,
    );
    expect(screen.getByText('Claude Code · opus')).toBeInTheDocument();
    rerender(<CardFace card={makeCard({ agent: 'generic' })} tags={[]} now={0} />);
    expect(screen.getByText('Generic terminal')).toBeInTheDocument();
    rerender(<CardFace card={makeCard({ agent: 'claudeCode' })} tags={[]} now={0} />);
    expect(screen.getByText('Claude Code')).toBeInTheDocument();
  });

  const tags: Tag[] = [
    { id: 't1', name: 'backend', color: '#6366f1' },
    { id: 't2', name: 'bug', color: '#ef4444' },
  ];

  it('shows title, badge, model, elapsed time and tags', () => {
    const now = 100 * MIN;
    render(
      <CardFace
        card={makeCard({
          title: 'Migrate auth',
          tagIds: ['t1', 't2'],
          model: 'opus',
          resolvedModel: { id: 'claude-opus', displayName: 'Opus' },
          status: makeStatus('running'),
          sessionStartedAt: now - 14 * MIN,
        })}
        tags={tags}
        now={now}
      />,
    );
    expect(screen.getByRole('heading', { name: 'Migrate auth' })).toBeInTheDocument();
    expect(screen.getByText('Running')).toBeInTheDocument();
    expect(screen.getByText('Claude Code · Opus · 14 min')).toBeInTheDocument();
    expect(screen.getByText('backend')).toBeInTheDocument();
    expect(screen.getByText('bug')).toBeInTheDocument();
  });

  it('shows the agent for generic cards and "silent for" on a stuck card', () => {
    const now = 100 * MIN;
    render(
      <CardFace
        card={makeCard({
          agent: 'generic',
          status: makeStatus('stuck', { lastSignalAt: now - 9 * MIN }),
          sessionStartedAt: now - 41 * MIN,
        })}
        tags={tags}
        now={now}
      />,
    );
    expect(screen.getByText('Generic terminal · 41 min · silent for 9 min')).toBeInTheDocument();
  });

  it('marks a draft with no data and surfaces the start-up notice', () => {
    render(<CardFace card={makeCard({ status: makeStatus('draft') })} tags={tags} now={0} />);
    expect(screen.getByText('Prompt in progress')).toBeInTheDocument();
    render(
      <CardFace
        card={makeCard({
          status: makeStatus('starting'),
          notices: [{ kind: 'answerPromptInTerminal' }],
        })}
        tags={tags}
        now={0}
      />,
    );
    expect(screen.getByText('Waiting for your answer in the terminal.')).toBeInTheDocument();
  });

  it('keeps the state badge independent of the column: it renders from status only', () => {
    render(
      <CardFace
        card={makeCard({ columnId: 'done', status: makeStatus('needsPermission') })}
        tags={tags}
        now={0}
      />,
    );
    expect(screen.getByText('Needs permission')).toBeInTheDocument();
  });
});

describe('NoticeList', () => {
  it('renders every notice kind in words the user can act on', () => {
    const notices: CardNotice[] = [
      { kind: 'answerPromptInTerminal' },
      { kind: 'degradedMode' },
      { kind: 'permissionDenied', toolName: 'Bash', reason: 'not allowed', at: 1 },
      { kind: 'turnError', error: 'overloaded', at: 1 },
      { kind: 'sharedWorkingDirectory', path: '/repo', otherCardIds: ['a', 'b'] },
      { kind: 'cliVersionUntested', found: '2.2.0', testedRange: '2.1.273 – 2.1.326' },
      { kind: 'transcriptUnavailable' },
    ];
    render(<NoticeList notices={notices} />);
    const items = screen.getAllByRole('listitem').map((li) => li.textContent);
    expect(items[0]).toContain('waiting for an answer in its terminal');
    expect(items[1]).toContain('Degraded mode');
    expect(items[2]).toContain('Bash');
    expect(items[3]).toContain('overloaded');
    expect(items[4]).toContain('/repo');
    expect(items[4]).toContain('2 other active cards');
    expect(items[5]).toContain('2.2.0');
    expect(items[5]).toContain('2.1.273 – 2.1.326');
    expect(items[6]).toContain('transcript');
  });

  it('renders nothing for an empty list', () => {
    const { container } = render(<NoticeList notices={[]} />);
    expect(container).toBeEmptyDOMElement();
  });
});
