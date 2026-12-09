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

  it('issue #25: a running card names its background tasks', () => {
    const { rerender } = render(<StateBadge state="running" backgroundTasks={2} />);
    expect(screen.getByText('Running · 2 background tasks')).toBeInTheDocument();
    rerender(<StateBadge state="running" backgroundTasks={1} />);
    expect(screen.getByText('Running · 1 background task')).toBeInTheDocument();
    rerender(<StateBadge state="running" backgroundTasks={0} />);
    expect(screen.getByText('Running')).toBeInTheDocument();
  });

  it('issue #25: background tasks show only while running', () => {
    render(<StateBadge state="waitingForMe" backgroundTasks={2} />);
    expect(screen.getByText('Waiting for me')).toBeInTheDocument();
  });

  it('has the nine labels of the states, Stopped included (issue #26)', () => {
    expect(ALL_STATES.map((s) => STATE_LABEL[s])).toEqual([
      'Draft',
      'Starting',
      'Running',
      'Needs permission',
      'Waiting for me',
      'Stuck',
      'Failed',
      'Stopped',
      'Ended',
    ]);
  });

  it('shows Stopped with its own state hook, separate from Ended', () => {
    const { container } = render(<StateBadge state="stopped" />);
    expect(screen.getByText('Stopped')).toBeInTheDocument();
    expect(container.querySelector('.badge--stopped')).not.toBeNull();
    expect(container.querySelector('.badge--ended')).toBeNull();
  });
});

describe('CardFace: flags and the reduced face (issue #26)', () => {
  const flagged = makeCard({
    title: 'Check billing',
    flagged: true,
    flagMessage: 'Ask finance first',
    agent: 'claudeCode',
    model: 'opus',
    status: makeStatus('needsPermission'),
    branchName: 'sy/check-billing',
  });

  it('full: the flag icon beside the title, and the message on one line with a tooltip', () => {
    render(<CardFace card={flagged} tags={[]} now={0} />);
    const icon = screen.getByRole('img', { name: 'Flagged: Ask finance first' });
    expect(icon).toHaveClass('card__flag');
    expect(screen.getByRole('heading', { name: 'Check billing' })).toBeInTheDocument();
    const message = screen.getByText('Ask finance first');
    expect(message).toHaveAttribute('title', 'Ask finance first');
    expect(message).toHaveClass('card__flag-message');
    expect(screen.getByText('Claude Code · opus')).toBeInTheDocument();
  });

  it('a flag without a message shows the icon only', () => {
    render(<CardFace card={makeCard({ flagged: true })} tags={[]} now={0} />);
    expect(screen.getByRole('img', { name: 'Flagged' })).toBeInTheDocument();
    expect(document.querySelector('.card__flag-message')).toBeNull();
  });

  it('an unflagged card shows no flag', () => {
    render(<CardFace card={makeCard()} tags={[]} now={0} />);
    expect(screen.queryByRole('img', { name: /Flagged/ })).toBeNull();
  });

  it('reduced: title, state badge and flag icon only, with the space name in views', () => {
    render(
      <CardFace
        card={flagged}
        tags={[{ id: 't', name: 'backend', color: '#6366f1' }]}
        now={0}
        detail="reduced"
        space={{ id: 'b-platform', name: 'Platform' }}
      />,
    );
    expect(screen.getByRole('heading', { name: 'Check billing' })).toBeInTheDocument();
    expect(screen.getByText('Needs permission')).toBeInTheDocument();
    expect(screen.getByText('Platform')).toBeInTheDocument();
    // The space's icon comes first: its letter on its colour, like the sidebar's.
    const icon = screen.getByText('Platform').previousElementSibling as HTMLElement;
    expect(icon).toHaveClass('monogram');
    expect(icon).toHaveTextContent('Pl');
    expect(icon.style.background).not.toBe('');
    expect(screen.getByRole('img', { name: 'Flagged: Ask finance first' })).toBeInTheDocument();
    // Everything else is left out, the message line included (the icon carries it in a tooltip).
    expect(screen.queryByText('Claude Code · opus')).toBeNull();
    expect(screen.queryByText('Ask finance first')).toBeNull();
    expect(screen.queryByText('sy/check-billing')).toBeNull();
    expect(document.querySelector('.card--reduced')).not.toBeNull();
  });

  it.each(['full', 'reduced'] as const)(
    '%s: the Remote Control badge shows while connected (issue #12)',
    (detail) => {
      const connected = makeCard({
        remoteControl: { requested: true, active: true, pending: null },
      });
      const { rerender } = render(<CardFace card={connected} tags={[]} now={0} detail={detail} />);
      expect(screen.getByText('Remote Control connected')).toBeInTheDocument();
      rerender(
        <CardFace
          card={{ ...connected, remoteControl: { requested: true, active: false, pending: null } }}
          tags={[]}
          now={0}
          detail={detail}
        />,
      );
      expect(screen.queryByText('Remote Control connected')).toBeNull();
    },
  );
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

  it('issue #25: the badge of a card waiting on background tasks counts them', () => {
    render(
      <CardFace
        card={makeCard({ status: makeStatus('running', { backgroundTasks: 2 }) })}
        tags={[]}
        now={0}
      />,
    );
    expect(screen.getByText('Running · 2 background tasks')).toBeInTheDocument();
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
      <CardFace card={makeCard({ status: makeStatus('needsPermission') })} tags={tags} now={0} />,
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
          error: 'path not found',
        },
        now,
      ),
    ).toBe(
      'Space instructions from git@github.com:acme/ai-rules.git: path not found. Last successful fetch 2 h ago.',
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
      'Global instructions from https://github.com/acme/rules.git were skipped: timed out after 10 s.',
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
    expect(screen.getByRole('listitem')).toHaveTextContent('were skipped: timed out after 10 s.');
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
