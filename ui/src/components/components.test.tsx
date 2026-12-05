import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { ALL_STATES, STATE_LABEL } from '../domain/format';
import { makeCard, makeStatus } from '../test/factories';
import type { CardNotice, Tag } from '../core/types';
import { CardFace } from './CardFace';
import { IssueContextLine, NoticeList, noticeText } from './DrawerSections';
import { IssueChip } from './IssueChip';
import { StateBadge } from './StateBadge';

const MIN = 60_000;

describe('StateBadge', () => {
  it.each(ALL_STATES)('renders the %s state with its label', (state) => {
    const { container } = render(<StateBadge state={state} />);
    expect(screen.getByText(STATE_LABEL[state])).toBeInTheDocument();
    expect(container.querySelector(`[data-state="${state}"]`)).not.toBeNull();
    expect(container.querySelector('.badge__icon')).toHaveAttribute('aria-hidden', 'true');
  });

  it('issue #25: a running card names its background agents', () => {
    const { rerender } = render(<StateBadge state="running" backgroundAgents={2} />);
    expect(screen.getByText('Running · 2 background agents')).toBeInTheDocument();
    rerender(<StateBadge state="running" backgroundAgents={1} />);
    expect(screen.getByText('Running · 1 background agent')).toBeInTheDocument();
    rerender(<StateBadge state="running" backgroundAgents={0} />);
    expect(screen.getByText('Running')).toBeInTheDocument();
  });

  it('issue #25: background agents show only while running', () => {
    render(<StateBadge state="waitingForMe" backgroundAgents={2} />);
    expect(screen.getByText('Waiting for me')).toBeInTheDocument();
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

  it('issue #25: the badge of a card waiting on background agents counts them', () => {
    render(
      <CardFace
        card={makeCard({ status: makeStatus('running', { backgroundAgents: 2 }) })}
        tags={[]}
        now={0}
      />,
    );
    expect(screen.getByText('Running · 2 background agents')).toBeInTheDocument();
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

  it('says which instructions came from a cached copy, and how old it is (issue #10)', () => {
    const now = 1_000_000_000;
    expect(
      noticeText(
        {
          kind: 'instructionsStale',
          level: 'board',
          url: 'git@github.com:acme/ai-rules.git',
          fetchedAt: now - 2 * 60 * MIN,
          error: 'fatal: Could not read from remote repository.',
        },
        now,
      ),
    ).toBe(
      'Board instructions: using the cached copy from 2 h ago (fetch failed: fatal: Could not read from remote repository.)',
    );
    expect(
      noticeText(
        {
          kind: 'instructionsStale',
          level: 'global',
          url: 'https://github.com/acme/rules.git',
          fetchedAt: null,
          error: 'timed out after 10 s',
        },
        now,
      ),
    ).toBe(
      'Global instructions from https://github.com/acme/rules.git were skipped: no cached copy (timed out after 10 s)',
    );
  });

  it('lists the instructionsStale notice with the others', () => {
    render(
      <NoticeList
        notices={[
          {
            kind: 'instructionsStale',
            level: 'global',
            url: 'https://github.com/acme/rules.git',
            fetchedAt: null,
            error: 'timed out after 10 s',
          },
        ]}
      />,
    );
    expect(screen.getByRole('listitem')).toHaveTextContent('were skipped: no cached copy');
  });

  it('renders nothing for an empty list', () => {
    const { container } = render(<NoticeList notices={[]} />);
    expect(container).toBeEmptyDOMElement();
  });
});

describe('IssueChip (issue #14)', () => {
  const issue = {
    repo: 'demo/shop-web',
    number: 14,
    url: 'https://github.com/demo/shop-web/issues/14',
  };

  it('is a button named after the issue that opens it', () => {
    const onOpen = vi.fn();
    render(<IssueChip issue={issue} onOpen={onOpen} />);
    const chip = screen.getByRole('button', { name: 'Issue demo/shop-web#14, open on GitHub' });
    expect(chip).toHaveTextContent('demo/shop-web#14');
    expect(chip).toHaveAttribute('title', issue.url);
    fireEvent.click(chip);
    expect(onOpen).toHaveBeenCalledTimes(1);
  });

  it('is plain text without a handler (inside another button, or while dragged)', () => {
    render(<IssueChip issue={issue} />);
    expect(screen.queryByRole('button')).toBeNull();
    expect(screen.getByText('demo/shop-web#14')).toBeInTheDocument();
  });

  it('shows on the face of an imported card only, as text, last', () => {
    const { container, rerender } = render(
      <CardFace card={makeCard({ issue })} tags={[]} now={0} />,
    );
    expect(screen.queryByRole('button')).toBeNull();
    const line = screen.getByText('demo/shop-web#14').closest('p');
    expect(line).toHaveClass('card__issue');
    expect(line).not.toHaveAttribute('aria-hidden');
    expect(container.querySelector('article')?.lastElementChild).toBe(line);
    rerender(<CardFace card={makeCard({ issue: null })} tags={[]} now={0} />);
    expect(screen.queryByText(/#14/)).toBeNull();
  });

  it('keeps only the room of the chip when the board lays its button over the card', () => {
    render(<CardFace card={makeCard({ issue })} tags={[]} now={0} issueSlot />);
    const line = screen.getByText('demo/shop-web#14').closest('p');
    expect(line).toHaveClass('card__issue', 'card__issue--slot');
    expect(line).toHaveAttribute('aria-hidden', 'true');
    expect(screen.queryByRole('button')).toBeNull();
  });
});

describe('IssueContextLine (issue #14)', () => {
  it('shows, read-only, the line sent above the prompt at start', () => {
    render(
      <IssueContextLine
        issue={{ repo: 'demo/x', number: 3, url: 'https://github.com/demo/x/issues/3' }}
      />,
    );
    const note = screen.getByRole('note', { name: 'Added at start' });
    expect(note).toHaveTextContent('Issue: demo/x#3 — https://github.com/demo/x/issues/3');
    expect(note).toHaveTextContent('sent before the prompt when the session starts');
    expect(note.querySelector('textarea, input')).toBeNull();
  });
});
