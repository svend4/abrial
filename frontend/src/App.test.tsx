import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { AppShell } from './App';
import CartridgeIngestWorkbench from './components/CartridgeIngestWorkbench';
import Dialog4Workbench from './components/Dialog4Workbench';
import FactList from './components/FactList';
import HypertableView from './components/HypertableView';
import InnovationLab from './components/InnovationLab';
import KnowledgeGraph from './components/KnowledgeGraph';
import MacroStudio from './components/MacroStudio';
import MatrixGraphWorkbench from './components/MatrixGraphWorkbench';
import RuleDebugger from './components/RuleDebugger';
import RuleStudioDocsWorkbench from './components/RuleStudioDocsWorkbench';
import SemanticSearch from './components/SemanticSearch';
import TrustGovernanceWorkbench from './components/TrustGovernanceWorkbench';
import WorkspaceOverview from './components/WorkspaceOverview';
import { offlineStore } from './storage/offlineStore';

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(status === 204 ? null : JSON.stringify(body), {
    status,
    headers: { 'Content-Type': 'application/json' },
  });
}

const sampleStats = {
  total_classes: 15,
  user_classes: 2,
  total_links: 19,
  user_links: 3,
  total_objects: 32,
  user_objects: 7,
  total_facts: 50,
  user_facts: 7,
  associations: 1,
  rules: 0,
};

const sampleWorkspaces = {
  knowledge_bases: [
    {
      id: 'family',
      name: 'Family Bidirectional VR (vr.htm)',
      description: 'Bidirectional virtual association Брат(X,Y).',
      preset: 'family',
      strict_v16: false,
      stats: sampleStats,
    },
    {
      id: 'banking',
      name: 'Banking Transient Events',
      description: 'Transient Transfer events with GE(V,0) invariant.',
      preset: 'banking',
      strict_v16: false,
      stats: { ...sampleStats, associations: 0, rules: 2 },
    },
  ],
  count: 2,
};

const sampleWorkspaceDetail = {
  ...sampleWorkspaces.knowledge_bases[0],
  classes: [
    {
      id: 20,
      name: 'Личность',
      categ: 'SET',
      parents: ['TOBJ'],
      genlk: null,
      is_nucleo: false,
    },
  ],
  links: [
    {
      id: 30,
      name: 'Родитель',
      ltype: 'REAL',
      arity: 2,
      aspects: [
        {
          id: 101,
          index: 0,
          name: 'Ребёнок',
          aspect_type: 'SET',
          form: '{&Личность}',
          domain: 'Личность',
          hold: false,
          is_ref: true,
          is_source: false,
          is_poly: false,
          is_local: false,
        },
        {
          id: 102,
          index: 1,
          name: 'Родитель',
          aspect_type: 'SET',
          form: '{&Личность}',
          domain: 'Личность',
          hold: false,
          is_ref: true,
          is_source: false,
          is_poly: false,
          is_local: false,
        },
      ],
      keys: [],
      is_nucleo: false,
    },
  ],
  associations: [{ link_id: 31, link_name: 'Брат', clause_count: 1 }],
  rules: [],
};

describe('Abrial Frontend UI', () => {
  const fetchMock = vi.fn<typeof fetch>();

  beforeEach(() => {
    fetchMock.mockReset();
    vi.stubGlobal('fetch', fetchMock);
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('loads health, workspaces, and switches active KB in AppShell', async () => {
    fetchMock.mockImplementation(async (input) => {
      const url = String(input);
      if (url.endsWith('/api/v1/health')) {
        return jsonResponse({
          status: 'healthy',
          version: '0.1.0',
          engine: 'abrial-core',
          workspaces: 2,
          timestamp: 1700000000,
        });
      }
      if (url.endsWith('/api/v1/kb')) {
        return jsonResponse(sampleWorkspaces);
      }
      if (url.includes('/api/v1/kb/family')) {
        return jsonResponse(sampleWorkspaceDetail);
      }
      if (url.includes('/api/v1/kb/banking')) {
        return jsonResponse({
          ...sampleWorkspaces.knowledge_bases[1],
          classes: [],
          links: [],
          associations: [],
          rules: [{ id: 1, name: 'RuleTransfer', lhs_count: 3, alternatives_count: 1, is_nucleo: false }],
        });
      }
      return jsonResponse({ error: { code: 'NOT_FOUND', message: 'not mocked' } }, 404);
    });

    render(
      <MemoryRouter
        initialEntries={['/']}
        future={{ v7_startTransition: true, v7_relativeSplatPath: true }}
      >
        <AppShell />
      </MemoryRouter>,
    );

    expect(await screen.findByText(/API healthy · v0.1.0/)).toBeInTheDocument();
    expect(await screen.findByRole('heading', { name: 'Family Bidirectional VR (vr.htm)' })).toBeInTheDocument();

    const picker = screen.getByLabelText('Active workspace');
    fireEvent.change(picker, { target: { value: 'banking' } });

    expect(await screen.findByRole('heading', { name: 'Banking Transient Events' })).toBeInTheDocument();
  });

  it('loads DDL and exports canonical .AB in WorkspaceOverview', async () => {
    const mutated = vi.fn();
    fetchMock.mockImplementation(async (input, init) => {
      const url = String(input);
      if (url.includes('/ddl') && init?.method === 'POST') {
        return jsonResponse({
          ok: true,
          load_report: {
            classes_loaded: 1,
            links_loaded: 1,
            objects_loaded: 2,
            facts_loaded: 1,
            associations_loaded: 0,
            rules_loaded: 0,
          },
          stats: sampleStats,
        });
      }
      if (url.includes('/export?format=json')) {
        return jsonResponse({ id: 'family', ddl: 'Личность:CLASS()\n' });
      }
      return jsonResponse(sampleWorkspaceDetail);
    });

    render(<WorkspaceOverview kbId="family" onWorkspaceMutated={mutated} />);

    expect(await screen.findByText('Личность')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('tab', { name: /n-ary Links/ }));
    expect((await screen.findAllByText('Родитель')).length).toBeGreaterThanOrEqual(2);
    expect(screen.getByText('Ребёнок')).toBeInTheDocument();

    const editor = screen.getByLabelText('Abrial DDL source');
    fireEvent.change(editor, { target: { value: 'City:CLASS()' } });
    fireEvent.click(screen.getByRole('button', { name: 'Apply DDL' }));

    expect(await screen.findByText(/DDL loaded atomically:/)).toBeInTheDocument();
    expect(mutated).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByRole('button', { name: 'Generate .AB Export' }));
    expect(await screen.findByText(/Личность:CLASS\(\)/)).toBeInTheDocument();
  });

  it('renders VR provenance tree, 0-column truth badges, and 422 unbound retry in SemanticSearch', async () => {
    fetchMock.mockImplementation(async (_input, init) => {
      const body = JSON.parse(String(init?.body ?? '{}')) as {
        expr: string;
        open_scan: boolean;
      };
      if (body.expr === 'Брат(Анна, B)') {
        return jsonResponse({
          relation: 'Брат',
          columns: ['B'],
          rows: [
            {
              bindings: { B: 'Иван' },
              values: {},
              trace: {
                atom: 'Брат(Анна, Иван)',
                kind: 'VIRT',
                bindings: { X: 'Анна', Y: 'Иван', Z: 'Папа' },
                children: [
                  {
                    atom: 'Родитель(Анна, Папа)',
                    kind: 'REAL',
                    bindings: {},
                    children: [],
                  },
                  {
                    atom: 'NE(Анна, Иван)',
                    kind: 'PRIM',
                    bindings: {},
                    children: [],
                  },
                ],
              },
            },
          ],
        });
      }
      if (body.expr === 'Брат(Иван, Пётр)') {
        return jsonResponse({
          relation: 'Брат',
          columns: [],
          rows: [
            {
              bindings: {},
              values: {},
              trace: {
                atom: 'Брат(Иван, Пётр)',
                kind: 'VIRT',
                bindings: {},
                children: [],
              },
            },
          ],
        });
      }
      if (body.expr === 'Брат(X, Y)' && !body.open_scan) {
        return jsonResponse(
          {
            error: {
              code: 'UNBOUND_ASSOCIATION',
              message: 'Virtual association query requires at least one bound argument',
            },
          },
          422,
        );
      }
      return jsonResponse({
        relation: 'Брат',
        columns: ['X', 'Y'],
        rows: [{ bindings: { X: 'Анна', Y: 'Иван' }, values: {}, trace: null }],
      });
    });

    render(
      <MemoryRouter future={{ v7_startTransition: true, v7_relativeSplatPath: true }}>
        <SemanticSearch kbId="family" preset="family" />
      </MemoryRouter>,
    );

    fireEvent.click(screen.getByRole('button', { name: 'Run Query' }));

    expect(await screen.findByText('Иван')).toBeInTheDocument();
    expect(await screen.findByText('Родитель(Анна, Папа)')).toBeInTheDocument();
    expect(screen.getByText('NE(Анна, Иван)')).toBeInTheDocument();

    // 0-column ground truth check
    const input = screen.getByLabelText('Abrial query expression');
    fireEvent.change(input, { target: { value: 'Брат(Иван, Пётр)' } });
    fireEvent.click(screen.getByRole('button', { name: 'Run Query' }));
    expect(await screen.findByText('TRUE (ground match)')).toBeInTheDocument();

    // 422 UNBOUND_ASSOCIATION + retry with allow open scan
    fireEvent.change(input, { target: { value: 'Брат(X, Y)' } });
    fireEvent.click(screen.getByRole('button', { name: 'Run Query' }));
    expect(await screen.findByText(/UNBOUND_ASSOCIATION/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Retry with Allow open scan' }));
    await waitFor(() => {
      expect(screen.getByText('Анна')).toBeInTheDocument();
    });
  });

  it('displays committed event trace and 409 rollback backtracking trace in FactList', async () => {
    const mutated = vi.fn();
    fetchMock.mockImplementation(async (input, init) => {
      const url = String(input);
      if (url.includes('/events') && init?.method === 'POST') {
        const body = JSON.parse(String(init.body ?? '{}')) as { expr: string };
        if (body.expr.includes('999')) {
          return jsonResponse(
            {
              error: {
                code: 'TRANSACTION_ROLLBACK',
                message: 'RuleNonNeg failed: GE(-899, 0) is false',
                trace: [
                  'assert_event Transfer(Alice, Bob, 999)',
                  'fire RuleTransfer -> Balance(Alice, -899)',
                  'fire RuleNonNeg -> FAIL, rolling back undo log',
                ],
              },
            },
            409,
          );
        }
        return jsonResponse({
          ok: true,
          tx: {
            root_fact: null,
            committed: true,
            steps: 3,
            trace: [
              'assert_event Transfer(Alice, Bob, 30)',
              'fire RuleTransfer -> Balance(Alice, 70), Balance(Bob, 80)',
              'retract transient event Transfer',
            ],
          },
          stats: sampleStats,
        });
      }
      if (url.includes('/facts?')) {
        return jsonResponse({
          facts: [
            {
              id: 42,
              link_id: 30,
              relation: 'Balance',
              arity: 2,
              args: [
                { aspect: 'Acc', object_id: 50, display: 'Alice', class_name: 'Account' },
                { aspect: 'Amount', object_id: 51, display: '100', class_name: 'INT' },
              ],
              is_nucleo: false,
              is_event: false,
            },
          ],
          count: 1,
          total: 1,
          offset: 0,
          limit: 50,
        });
      }
      return jsonResponse(sampleWorkspaceDetail);
    });

    render(<FactList kbId="banking" preset="banking" onWorkspaceMutated={mutated} />);

    expect(await screen.findByText('Alice')).toBeInTheDocument();

    // Commit transient event
    fireEvent.click(screen.getByRole('button', { name: 'Fire Event' }));
    expect(await screen.findByText('COMMITTED')).toBeInTheDocument();
    expect(screen.getByText(/retract transient event Transfer/)).toBeInTheDocument();
    expect(mutated).toHaveBeenCalledTimes(1);

    // Trigger 409 TRANSACTION_ROLLBACK
    fireEvent.click(screen.getByRole('button', { name: /Overdraft Rollback/ }));
    expect(await screen.findByText('TRANSACTION ROLLBACK (409)')).toBeInTheDocument();
    expect(screen.getByText(/RuleNonNeg failed: GE\(-899, 0\) is false/)).toBeInTheDocument();
    expect(screen.getByText(/rolling back undo log/)).toBeInTheDocument();
  });

  it('renders n-ary hyperedge diamonds and inspects object aspects in KnowledgeGraph', async () => {
    fetchMock.mockImplementation(async (input) => {
      const url = String(input);
      if (url.includes('/graph?')) {
        return jsonResponse({
          mode: 'data',
          truncated: false,
          nodes: [
            {
              id: 'obj:50',
              object_id: 50,
              kind: 'entity',
              label: 'Acme',
              class_name: 'Supplier',
              categ: null,
              is_nucleo: false,
            },
            {
              id: 'fact:99',
              object_id: null,
              kind: 'hyperedge',
              label: 'Supply',
              class_name: 'LINK',
              categ: null,
              is_nucleo: false,
            },
          ],
          edges: [
            {
              id: 'e:99:0',
              source: 'fact:99',
              target: 'obj:50',
              relation: 'Supply',
              aspect_name: 'S',
              aspect_form: '{&Supplier}',
              fact_id: 99,
            },
          ],
        });
      }
      if (url.includes('/nav/50')) {
        return jsonResponse({
          object_id: 50,
          display: 'Acme',
          class_name: 'Supplier',
          is_nucleo: false,
          aspects: [
            {
              summary: {
                link_id: 30,
                link_name: 'Supply',
                aspect_idx: 0,
                aspect_name: 'S',
                aspect_type: 'SET',
                count: 1,
              },
              facts: [
                {
                  id: 99,
                  link_id: 30,
                  relation: 'Supply',
                  arity: 3,
                  args: [
                    { aspect: 'S', object_id: 50, display: 'Acme', class_name: 'Supplier' },
                  ],
                  is_nucleo: false,
                  is_event: false,
                },
              ],
            },
          ],
        });
      }
      return jsonResponse({ error: { code: 'NOT_FOUND', message: 'not mocked' } }, 404);
    });

    const { container } = render(
      <MemoryRouter future={{ v7_startTransition: true, v7_relativeSplatPath: true }}>
        <KnowledgeGraph kbId="supply" />
      </MemoryRouter>,
    );

    expect(await screen.findByText(/2 nodes · 1 edges/)).toBeInTheDocument();
    await waitFor(() => {
      expect(container.querySelector('polygon')).not.toBeNull();
      expect(container.querySelector('circle')).not.toBeNull();
    });

    const entityGroup = container.querySelector('circle')?.parentElement;
    expect(entityGroup).not.toBeNull();
    if (entityGroup) {
      fireEvent.click(entityGroup);
    }

    expect(await screen.findByText('Supply.S')).toBeInTheDocument();
    expect(screen.getByText(/OID #50/)).toBeInTheDocument();
  });

  it('triggers Undo with If-Match revision header and displays Disk persistence badge', async () => {
    let undoHeaders: HeadersInit | undefined;
    fetchMock.mockImplementation(async (input, init) => {
      const url = String(input);
      if (url.endsWith('/api/v1/health')) {
        return jsonResponse({
          status: 'healthy',
          version: '0.1.0',
          engine: 'abrial-core',
          workspaces: 1,
          persistent: true,
          timestamp: 1700000000,
        });
      }
      if (url.endsWith('/api/v1/kb')) {
        return jsonResponse({
          knowledge_bases: [
            {
              ...sampleWorkspaces.knowledge_bases[0],
              revision: 2,
              can_undo: true,
              can_redo: false,
              undo_label: 'Assert Пол(Папа, Муж)',
              redo_label: null,
            },
          ],
          count: 1,
        });
      }
      if (url.includes('/undo') && init?.method === 'POST') {
        undoHeaders = init.headers;
        return jsonResponse({
          ok: true,
          workspace: {
            ...sampleWorkspaces.knowledge_bases[0],
            revision: 3,
            can_undo: false,
            can_redo: true,
          },
        });
      }
      if (url.includes('/history')) {
        return jsonResponse({
          id: 'family',
          revision: 2,
          can_undo: true,
          can_redo: false,
          undo_label: 'Assert Пол(Папа, Муж)',
          redo_label: null,
          total: 1,
          entries: [],
        });
      }
      return jsonResponse(sampleWorkspaceDetail);
    });

    render(
      <MemoryRouter
        initialEntries={['/']}
        future={{ v7_startTransition: true, v7_relativeSplatPath: true }}
      >
        <AppShell />
      </MemoryRouter>,
    );

    expect(await screen.findByText(/API healthy · v0.1.0 · Disk/)).toBeInTheDocument();
    expect((await screen.findAllByText('rev #2')).length).toBeGreaterThanOrEqual(1);

    fireEvent.click(screen.getByRole('button', { name: 'Undo' }));
    await waitFor(() => {
      expect(undoHeaders).toBeDefined();
    });
    expect((undoHeaders as Record<string, string>)['If-Match']).toBe('"2"');
  });

  it('shows persisted journal entries in History tab and imports .AB file into DDL editor', async () => {
    fetchMock.mockImplementation(async (input) => {
      const url = String(input);
      if (url.includes('/history')) {
        return jsonResponse({
          id: 'family',
          revision: 3,
          can_undo: true,
          can_redo: false,
          undo_label: 'Assert Пол(Папа, Муж)',
          redo_label: null,
          total: 2,
          entries: [
            {
              seq: 2,
              revision: 3,
              timestamp: 1700000100,
              op: 'assert_fact',
              summary: 'Assert Пол(Папа, Муж)',
              steps: 4,
              events_count: 3,
            },
            {
              seq: 1,
              revision: 1,
              timestamp: 1700000000,
              op: 'create',
              summary: 'Created workspace',
              steps: 0,
              events_count: 0,
            },
          ],
        });
      }
      return jsonResponse({ ...sampleWorkspaceDetail, revision: 3 });
    });

    render(<WorkspaceOverview kbId="family" onWorkspaceMutated={vi.fn()} />);

    const historyTab = await screen.findByRole('tab', { name: /History \(2\)/ });
    fireEvent.click(historyTab);
    expect(await screen.findByText('Assert Пол(Папа, Муж)')).toBeInTheDocument();

    const fileInput = screen.getByLabelText('Import .AB file into DDL editor');
    const mockFile = {
      name: 'demo.ab',
      text: vi.fn().mockResolvedValue('City:CLASS()\nParis:City\n'),
    };
    fireEvent.change(fileInput, { target: { files: [mockFile] } });

    await waitFor(() => {
      expect(screen.getByLabelText('Abrial DDL source')).toHaveValue('City:CLASS()\nParis:City\n');
    });
  });

  it('steps through structured RuleDebugger events including bindings and backtracking', () => {
    render(
      <RuleDebugger
        events={[
          {
            step: 1,
            depth: 0,
            kind: 'root_event',
            rule_name: null,
            alt_index: null,
            alt_total: null,
            bindings: {},
            detail: 'Transfer(Alice, Bob, 999)',
          },
          {
            step: 2,
            depth: 0,
            kind: 'try_rule',
            rule_name: 'RuleTransfer',
            alt_index: 1,
            alt_total: 1,
            bindings: { From: 'Alice', To: 'Bob', Amt: '999' },
            detail: 'Try RuleTransfer branch #1/1',
          },
          {
            step: 3,
            depth: 2,
            kind: 'backtrack',
            rule_name: 'RuleNonNeg',
            alt_index: 1,
            alt_total: 1,
            bindings: { A: 'Alice', V: '-899' },
            detail: 'Backtrack RuleNonNeg branch #1/1: GE(-899, 0) failed',
          },
          {
            step: 4,
            depth: 0,
            kind: 'rollback',
            rule_name: null,
            alt_index: null,
            alt_total: null,
            bindings: {},
            detail: 'rule RuleTransfer failed',
          },
        ]}
        rawTrace={['[root event] Transfer(Alice, Bob, 999)']}
      />,
    );

    expect(screen.getByText('Step 1 / 4')).toBeInTheDocument();
    expect(screen.getByText('1 backtrack')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Next' }));
    expect(screen.getByText('Step 2 / 4')).toBeInTheDocument();
    expect(screen.getByText('RuleTransfer')).toBeInTheDocument();
    expect(screen.getByText('Alice')).toBeInTheDocument();
    expect(screen.getByText('999')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Next' }));
    expect(screen.getByText('Step 3 / 4')).toBeInTheDocument();
    expect(screen.getByText('-899')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Last' }));
    expect(screen.getByText('Step 4 / 4')).toBeInTheDocument();
  });

  it('supports LIST MOVE reordering, Ego-Graph focus, and VR path highlighting in KnowledgeGraph', async () => {
    const requestedUrls: string[] = [];
    let moveBody: Record<string, unknown> | null = null;

    fetchMock.mockImplementation(async (input, init) => {
      const url = String(input);
      requestedUrls.push(url);
      if (url.includes('/list/move') && init?.method === 'POST') {
        moveBody = JSON.parse(String(init.body ?? '{}')) as Record<string, unknown>;
        return jsonResponse({
          ok: true,
          revision: 2,
          workspace: sampleWorkspaces.knowledge_bases[0],
        });
      }
      if (url.includes('/query') && init?.method === 'POST') {
        return jsonResponse({
          relation: 'Contains',
          columns: ['T'],
          rows: [
            {
              bindings: { T: 'T2' },
              values: {},
              trace: {
                atom: 'Contains(Mix, T2)',
                kind: 'REAL',
                fact_id: 11,
                object_ids: [50, 52],
                bindings: {},
                children: [],
              },
            },
          ],
        });
      }
      if (url.includes('/graph?')) {
        return jsonResponse({
          mode: 'data',
          truncated: false,
          total_nodes: 3,
          total_edges: 2,
          focus_object_id: url.includes('focus=50') ? 50 : null,
          hops: url.includes('focus=50') ? 1 : null,
          nodes: [
            {
              id: 'obj:50',
              object_id: 50,
              kind: 'object',
              label: 'Mix',
              class_name: 'Playlist',
              categ: 'ITEM',
              is_nucleo: false,
            },
          ],
          edges: [],
        });
      }
      if (url.includes('/nav/50')) {
        return jsonResponse({
          object_id: 50,
          display: 'Mix',
          class_name: 'Playlist',
          is_nucleo: false,
          aspects: [
            {
              summary: {
                link_id: 30,
                link_name: 'Contains',
                aspect_idx: 0,
                aspect_name: 'Pl',
                aspect_type: 'LIST',
                count: 2,
              },
              facts: [
                {
                  id: 10,
                  link_id: 30,
                  relation: 'Contains',
                  arity: 2,
                  args: [
                    { aspect: 'Pl', object_id: 50, display: 'Mix', class_name: 'Playlist' },
                    { aspect: 'Item', object_id: 51, display: 'T1', class_name: 'Track' },
                  ],
                  is_nucleo: false,
                  is_event: false,
                },
                {
                  id: 11,
                  link_id: 30,
                  relation: 'Contains',
                  arity: 2,
                  args: [
                    { aspect: 'Pl', object_id: 50, display: 'Mix', class_name: 'Playlist' },
                    { aspect: 'Item', object_id: 52, display: 'T2', class_name: 'Track' },
                  ],
                  is_nucleo: false,
                  is_event: false,
                },
              ],
            },
          ],
        });
      }
      return jsonResponse(sampleWorkspaceDetail);
    });

    const { container } = render(
      <MemoryRouter future={{ v7_startTransition: true, v7_relativeSplatPath: true }}>
        <KnowledgeGraph kbId="playlist" onWorkspaceMutated={vi.fn()} />
      </MemoryRouter>,
    );

    await waitFor(() => {
      expect(container.querySelector('circle')).not.toBeNull();
    });
    const entityGroup = container.querySelector('circle')?.parentElement;
    if (entityGroup) {
      fireEvent.click(entityGroup);
    }

    const moveUpBtn = await screen.findByLabelText('Move fact #11 up');
    fireEvent.click(moveUpBtn);
    await waitFor(() => {
      expect(moveBody).not.toBeNull();
    });
    expect(moveBody).toMatchObject({
      link_name: 'Contains',
      aspect_name: 'Pl',
      object_id: 50,
      fact_id: 11,
      new_pos: 0,
    });

    // Focus 1-hop Ego-Graph
    fireEvent.click(screen.getByRole('button', { name: 'Focus Ego (1h)' }));
    await waitFor(() => {
      expect(requestedUrls.some((u) => u.includes('focus=50') && u.includes('hops=1'))).toBe(true);
    });

    // Highlight VR path
    fireEvent.change(screen.getByLabelText('Highlight VR query on graph'), {
      target: { value: 'Contains(Mix, T)' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Highlight Path' }));
    expect(await screen.findByText(/VR Proof Highlight:/)).toBeInTheDocument();
  });

  it('displays v3.0 metadata, compares .AB revision diff, and restores a saved revision', async () => {
    let restoreCalled = false;
    fetchMock.mockImplementation(async (input, init) => {
      const url = String(input);
      if (url.includes('/revisions/1/restore') && init?.method === 'POST') {
        restoreCalled = true;
        return jsonResponse({
          ok: true,
          restored_from: 1,
          workspace: { ...sampleWorkspaces.knowledge_bases[0], revision: 3 },
        });
      }
      if (url.includes('/revisions')) {
        return jsonResponse({
          id: 'family',
          current_revision: 2,
          revisions: [1, 2],
        });
      }
      if (url.includes('/diff?')) {
        return jsonResponse({
          from_rev: 1,
          to_rev: 2,
          added: 1,
          removed: 0,
          unchanged: 1,
          lines: [
            { kind: 'same', old_line: 1, new_line: 1, text: 'Личность:CLASS()' },
            { kind: 'add', old_line: null, new_line: 2, text: ' Пол(Папа,Муж)' },
          ],
        });
      }
      if (url.includes('/history')) {
        return jsonResponse({
          id: 'family',
          revision: 2,
          can_undo: true,
          can_redo: false,
          undo_label: 'Assert Пол(Папа, Муж)',
          redo_label: null,
          total: 2,
          entries: [
            {
              seq: 2,
              revision: 2,
              timestamp: 1700000100,
              op: 'assert_fact',
              summary: 'Assert Пол(Папа, Муж)',
              steps: 1,
              events_count: 2,
            },
            {
              seq: 1,
              revision: 1,
              timestamp: 1700000000,
              op: 'create',
              summary: 'Created workspace',
              steps: 0,
              events_count: 0,
            },
          ],
        });
      }
      return jsonResponse({
        ...sampleWorkspaceDetail,
        revision: 2,
        metadata: [
          { relation: 'NICKNAME', target: 'CLASS', text: 'TestDB' },
          { relation: 'COMMENT', target: 'CLASS', text: 'Analysis DB' },
        ],
      });
    });

    render(<WorkspaceOverview kbId="family" onWorkspaceMutated={vi.fn()} />);

    expect(await screen.findByText(/TestDB/)).toBeInTheDocument();
    expect(screen.getByText(/Analysis DB/)).toBeInTheDocument();

    fireEvent.click(await screen.findByRole('tab', { name: /History \(2\)/ }));
    fireEvent.click(await screen.findByRole('button', { name: 'Compare .AB' }));
    expect(await screen.findByText('+1')).toBeInTheDocument();
    expect(screen.getByText(/Пол\(Папа,Муж\)/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Restore rev #1' }));
    await waitFor(() => {
      expect(restoreCalled).toBe(true);
    });
    expect(await screen.findByText(/Restored workspace from rev #1/)).toBeInTheDocument();
  });

  it('sends If-Match revision header on FactList and KnowledgeGraph mutations', async () => {
    const sentIfMatch: Array<{ url: string; method: string; ifMatch: string | null }> = [];
    fetchMock.mockImplementation(async (input, init) => {
      const url = String(input);
      const method = init?.method ?? 'GET';
      const headers = (init?.headers ?? {}) as Record<string, string>;
      if (method !== 'GET') {
        sentIfMatch.push({
          url,
          method,
          ifMatch: headers['If-Match'] ?? headers['if-match'] ?? null,
        });
      }
      if (url.includes('/facts') && method === 'POST') {
        return jsonResponse(
          {
            ok: true,
            revision: 8,
            tx: { committed: true, root_fact: 2, steps: 1, trace: ['[root]'], events: [] },
            stats: sampleWorkspaceDetail.stats,
          },
          201,
        );
      }
      if (url.includes('/facts/1') && method === 'DELETE') {
        return new Response(null, { status: 204 });
      }
      if (url.includes('/facts')) {
        return jsonResponse({
          facts: [
            {
              id: 1,
              link_id: 20,
              relation: 'Пол',
              arity: 2,
              args: [
                { aspect: 'Имя', object_id: 100, display: 'Пётр', class_name: 'Личность' },
                { aspect: 'Пол', object_id: 101, display: 'Муж', class_name: 'Пол' },
              ],
              is_nucleo: false,
              is_event: false,
            },
          ],
          count: 1,
          total: 1,
          offset: 0,
          limit: 50,
        });
      }
      if (url.includes('/list/move') && method === 'POST') {
        return jsonResponse({
          ok: true,
          revision: 9,
          workspace: { ...sampleWorkspaces.knowledge_bases[0], revision: 9 },
        });
      }
      if (url.includes('/graph')) {
        return jsonResponse({
          mode: 'data',
          nodes: [
            {
              id: 'obj:50',
              object_id: 50,
              kind: 'object',
              label: 'Mix',
              class_name: 'Playlist',
              categ: 'ITEM',
              is_nucleo: false,
            },
          ],
          edges: [],
          total_nodes: 1,
          total_edges: 0,
          truncated: false,
          available_relations: ['Contains'],
          available_classes: ['Playlist'],
          focus_object_id: null,
          hops: 1,
        });
      }
      if (url.includes('/nav/50')) {
        return jsonResponse({
          object_id: 50,
          display: 'Mix',
          class_name: 'Playlist',
          aspects: [
            {
              summary: {
                link_id: 30,
                link_name: 'Contains',
                aspect_idx: 0,
                aspect_name: 'Pl',
                aspect_type: 'LIST',
                count: 2,
              },
              facts: [
                {
                  id: 10,
                  link_id: 30,
                  relation: 'Contains',
                  arity: 2,
                  args: [
                    { aspect: 'Pl', object_id: 50, display: 'Mix', class_name: 'Playlist' },
                    { aspect: 'Item', object_id: 51, display: 'T1', class_name: 'Track' },
                  ],
                  is_nucleo: false,
                  is_event: false,
                },
                {
                  id: 11,
                  link_id: 30,
                  relation: 'Contains',
                  arity: 2,
                  args: [
                    { aspect: 'Pl', object_id: 50, display: 'Mix', class_name: 'Playlist' },
                    { aspect: 'Item', object_id: 52, display: 'T2', class_name: 'Track' },
                  ],
                  is_nucleo: false,
                  is_event: false,
                },
              ],
            },
          ],
        });
      }
      return jsonResponse(sampleWorkspaceDetail);
    });

    const { unmount } = render(
      <FactList kbId="family" preset="family" currentRevision={7} onWorkspaceMutated={vi.fn()} />,
    );
    const input = await screen.findByPlaceholderText(/Beg\(W1, 10\)/);
    fireEvent.change(input, { target: { value: 'Пол(Папа, Муж)' } });
    fireEvent.click(screen.getByRole('button', { name: 'Assert Fact' }));
    await waitFor(() => {
      expect(sentIfMatch.some((r) => r.url.includes('/facts') && r.method === 'POST')).toBe(true);
    });
    expect(sentIfMatch[0].ifMatch).toBe('"7"');

    const retractBtn = await screen.findByRole('button', { name: 'Retract' });
    fireEvent.click(retractBtn);
    await waitFor(() => {
      expect(sentIfMatch.some((r) => r.url.includes('/facts/1') && r.method === 'DELETE')).toBe(
        true,
      );
    });
    expect(sentIfMatch.find((r) => r.method === 'DELETE')?.ifMatch).toBe('"7"');
    unmount();

    const { container } = render(
      <MemoryRouter future={{ v7_startTransition: true, v7_relativeSplatPath: true }}>
        <KnowledgeGraph kbId="playlist" currentRevision={7} onWorkspaceMutated={vi.fn()} />
      </MemoryRouter>,
    );
    await waitFor(() => {
      expect(container.querySelector('circle')).not.toBeNull();
    });
    const entityGroup = container.querySelector('circle')?.parentElement;
    if (entityGroup) {
      fireEvent.click(entityGroup);
    }
    const moveUpBtn = await screen.findByLabelText('Move fact #11 up');
    fireEvent.click(moveUpBtn);
    await waitFor(() => {
      expect(sentIfMatch.some((r) => r.url.includes('/list/move'))).toBe(true);
    });
    expect(sentIfMatch.find((r) => r.url.includes('/list/move'))?.ifMatch).toBe('"7"');
  });

  it('renders virtual aspects with VIRT badge and hides Retract controls in KnowledgeGraph Navigator', async () => {
    fetchMock.mockImplementation(async (input) => {
      const url = String(input);
      if (url.includes('/graph')) {
        return jsonResponse({
          mode: 'data',
          nodes: [
            {
              id: 'obj:102',
              object_id: 102,
              kind: 'object',
              label: 'Анна',
              class_name: 'Личность',
              categ: 'ITEM',
              is_nucleo: false,
            },
          ],
          edges: [],
          total_nodes: 1,
          total_edges: 0,
          truncated: false,
          available_relations: ['Родитель'],
          available_classes: ['Личность'],
          focus_object_id: null,
          hops: 1,
        });
      }
      if (url.includes('/nav/102')) {
        return jsonResponse({
          object_id: 102,
          display: 'Анна',
          class_name: 'Личность',
          is_nucleo: false,
          aspects: [
            {
              summary: {
                link_id: 22,
                link_name: 'Брат',
                aspect_idx: 0,
                aspect_name: 'Брат_для',
                aspect_type: 'SET',
                count: 1,
                is_virtual: true,
              },
              facts: [
                {
                  id: 0,
                  link_id: 22,
                  relation: 'Брат',
                  arity: 2,
                  args: [
                    { aspect: 'Брат_для', object_id: 102, display: 'Анна', class_name: 'Личность' },
                    { aspect: 'Брат', object_id: 100, display: 'Пётр', class_name: 'Личность' },
                  ],
                  is_nucleo: false,
                  is_event: false,
                  is_virtual: true,
                },
              ],
            },
          ],
        });
      }
      return jsonResponse(sampleWorkspaceDetail);
    });

    const { container } = render(
      <MemoryRouter future={{ v7_startTransition: true, v7_relativeSplatPath: true }}>
        <KnowledgeGraph kbId="family" currentRevision={1} onWorkspaceMutated={vi.fn()} />
      </MemoryRouter>,
    );

    await waitFor(() => {
      expect(container.querySelector('circle')).not.toBeNull();
    });
    const entityGroup = container.querySelector('circle')?.parentElement;
    if (entityGroup) {
      fireEvent.click(entityGroup);
    }

    expect(await screen.findByText('Брат.Брат_для')).toBeInTheDocument();
    expect(screen.getAllByText('VIRT').length).toBeGreaterThanOrEqual(1);
    expect(screen.getByRole('button', { name: 'Пётр' })).toBeInTheDocument();
    expect(screen.queryByLabelText(/Retract fact/)).toBeNull();
  });

  it('supports Rename, FORALLASP empty aspects, Clear aspect (with 409 HOLD error), and Delete Object in KnowledgeGraph', async () => {
    const mutated = vi.fn();
    const calls: Array<{ method: string; url: string; body?: string; ifMatch?: string }> = [];

    fetchMock.mockImplementation(async (input, init) => {
      const url = String(input);
      const method = init?.method ?? 'GET';
      const headers = (init?.headers ?? {}) as Record<string, string>;
      calls.push({
        method,
        url,
        body: init?.body ? String(init.body) : undefined,
        ifMatch: headers['If-Match'],
      });

      if (url.includes('/graph')) {
        return jsonResponse({
          mode: 'data',
          truncated: false,
          nodes: [
            {
              id: 'obj:50',
              object_id: 50,
              kind: 'entity',
              label: 'Acme',
              class_name: 'Supplier',
              categ: 'ITEM',
              is_nucleo: false,
            },
          ],
          edges: [],
        });
      }
      if (url.includes('/nav/50/aspects/Supply/S') && method === 'DELETE') {
        return jsonResponse(
          {
            error: {
              code: 'HOLDING_ASPECT_PROTECTED',
              message: 'Cannot clear holding aspect Supply.S',
            },
          },
          409,
        );
      }
      if (url.includes('/nav/50')) {
        const includeEmpty = url.includes('include_empty=true');
        return jsonResponse({
          object_id: 50,
          display: 'Acme',
          name: 'Acme',
          class_name: 'Supplier',
          categ: 'ITEM',
          value: null,
          is_nucleo: false,
          aspects: [
            {
              summary: {
                link_id: 30,
                link_name: 'Supply',
                aspect_idx: 0,
                aspect_name: 'S',
                aspect_type: 'SET',
                count: 1,
                is_virtual: false,
              },
              facts: [
                {
                  id: 99,
                  link_id: 30,
                  relation: 'Supply',
                  arity: 2,
                  args: [
                    { aspect: 'S', object_id: 50, display: 'Acme', class_name: 'Supplier' },
                  ],
                  is_nucleo: false,
                  is_event: false,
                },
              ],
            },
            ...(includeEmpty
              ? [
                  {
                    summary: {
                      link_id: 31,
                      link_name: 'Alias',
                      aspect_idx: 0,
                      aspect_name: 'Owner',
                      aspect_type: 'SET',
                      count: 0,
                      is_virtual: false,
                    },
                    facts: [],
                  },
                ]
              : []),
          ],
        });
      }
      if (url.includes('/objects/50') && method === 'PATCH') {
        return jsonResponse({
          ok: true,
          revision: 6,
          object: {
            object_id: 50,
            display: 'AcmeCorp',
            name: 'AcmeCorp',
            class_name: 'Supplier',
            categ: 'ITEM',
            value: null,
            is_nucleo: false,
          },
          stats: sampleStats,
        });
      }
      if (url.includes('/objects/50') && method === 'DELETE') {
        return jsonResponse(null, 204);
      }
      return jsonResponse(sampleWorkspaceDetail);
    });

    const { container } = render(
      <MemoryRouter future={{ v7_startTransition: true, v7_relativeSplatPath: true }}>
        <KnowledgeGraph kbId="supply" currentRevision={5} onWorkspaceMutated={mutated} />
      </MemoryRouter>,
    );

    await waitFor(() => {
      expect(container.querySelector('circle')).not.toBeNull();
    });
    const entityGroup = container.querySelector('circle')?.parentElement;
    if (entityGroup) {
      fireEvent.click(entityGroup);
    }

    // Rename object (`PATCH /objects/50` with If-Match: "5")
    const renameInput = await screen.findByLabelText('Rename object');
    fireEvent.change(renameInput, { target: { value: 'AcmeCorp' } });
    fireEvent.click(screen.getByRole('button', { name: 'Rename' }));
    await waitFor(() => {
      expect(calls.some((c) => c.method === 'PATCH' && c.url.includes('/objects/50'))).toBe(true);
    });
    const patchCall = calls.find((c) => c.method === 'PATCH');
    expect(patchCall?.ifMatch).toBe('"5"');
    expect(patchCall?.body).toContain('AcmeCorp');

    // Toggle FORALLASP (`include_empty=true`) and verify empty aspect appears
    fireEvent.click(screen.getByLabelText('Show empty aspects (FORALLASP)'));
    expect(await screen.findByText('Alias.Owner')).toBeInTheDocument();
    expect(screen.getByText('No facts in this aspect.')).toBeInTheDocument();

    // Clear aspect triggers `_DELA` and surfaces 409 HOLDING_ASPECT_PROTECTED
    fireEvent.click(screen.getByLabelText('Clear aspect Supply.S'));
    expect(await screen.findByText(/HOLDING_ASPECT_PROTECTED/)).toBeInTheDocument();

    // Delete object triggers `DELETE /objects/50` with If-Match
    fireEvent.click(screen.getByLabelText('Delete selected object'));
    await waitFor(() => {
      expect(calls.some((c) => c.method === 'DELETE' && c.url.includes('/objects/50'))).toBe(true);
    });
    expect(calls.find((c) => c.method === 'DELETE' && c.url.includes('/objects/50'))?.ifMatch).toBe(
      '"5"',
    );
    expect(mutated).toHaveBeenCalled();
  });

  it('supports scoped .AB export and schema deletion with If-Match in WorkspaceOverview', async () => {
    const mutated = vi.fn();
    const calls: Array<{ method: string; url: string; ifMatch?: string }> = [];

    fetchMock.mockImplementation(async (input, init) => {
      const url = String(input);
      const method = init?.method ?? 'GET';
      const headers = (init?.headers ?? {}) as Record<string, string>;
      calls.push({ method, url, ifMatch: headers['If-Match'] });

      if (url.includes('/export?format=json&scope=struct')) {
        return jsonResponse({
          id: 'family',
          revision: 4,
          scope: 'struct',
          ddl: 'Личность:CLASS()\n',
        });
      }
      if (url.includes('/schema/class/') && method === 'DELETE') {
        return jsonResponse({
          ok: true,
          kind: 'class',
          name: 'Личность',
          revision: 5,
          stats: sampleStats,
        });
      }
      if (url.includes('/schema/association/') && method === 'DELETE') {
        return jsonResponse({
          ok: true,
          kind: 'association',
          name: 'Брат',
          revision: 6,
          stats: sampleStats,
        });
      }
      if (url.includes('/history')) {
        return jsonResponse({
          id: 'family',
          revision: 4,
          can_undo: false,
          can_redo: false,
          undo_label: null,
          redo_label: null,
          total: 0,
          entries: [],
        });
      }
      if (url.includes('/revisions')) {
        return jsonResponse({ id: 'family', current_revision: 4, revisions: [4] });
      }
      return jsonResponse({ ...sampleWorkspaceDetail, revision: 4 });
    });

    render(<WorkspaceOverview kbId="family" onWorkspaceMutated={mutated} />);
    expect(await screen.findByText('Личность')).toBeInTheDocument();

    // Scoped export (`scope=struct`)
    fireEvent.change(screen.getByLabelText('Export DDL scope'), { target: { value: 'struct' } });
    fireEvent.click(screen.getByRole('button', { name: 'Generate .AB Export' }));
    expect(await screen.findByText(/Личность:CLASS\(\)/)).toBeInTheDocument();
    expect(calls.some((c) => c.url.includes('/export?format=json&scope=struct'))).toBe(true);

    // Delete user class with If-Match: "4"
    fireEvent.click(screen.getByLabelText('Delete class Личность'));
    expect(await screen.findByText(/Deleted class 'Личность'/)).toBeInTheDocument();
    const delClassCall = calls.find((c) => c.method === 'DELETE' && c.url.includes('/schema/class/'));
    expect(delClassCall?.ifMatch).toBe('"4"');

    // Switch to VR & Rules tab and delete association
    fireEvent.click(screen.getByRole('tab', { name: /VR & Rules/ }));
    fireEvent.click(await screen.findByLabelText('Delete association Брат'));
    expect(await screen.findByText(/Deleted association 'Брат'/)).toBeInTheDocument();
    expect(mutated).toHaveBeenCalledTimes(2);
  });

  it('evaluates Abris 1 macros, toggles sandboxed HTML preview, and manages MACRO\\MACRO library with If-Match', async () => {
    const mutated = vi.fn();
    let storedMacros = [
      { name: 'Bio', object_id: 601, body: '<b><#NAME></b>', length: 14 },
    ];
    const calls: Array<{ method: string; url: string; ifMatch?: string; body?: string }> = [];

    fetchMock.mockImplementation(async (input, init) => {
      const url = String(input);
      const method = init?.method ?? 'GET';
      const headers = new Headers(init?.headers);
      const bodyStr = typeof init?.body === 'string' ? init.body : undefined;
      calls.push({ method, url, ifMatch: headers.get('If-Match') ?? undefined, body: bodyStr });

      if (url.includes('/objects')) {
        return jsonResponse({
          objects: [
            {
              object_id: 483,
              display: 'Иван',
              name: 'Иван',
              class_name: 'Личность',
              categ: 'ITEM',
              value: null,
              is_nucleo: false,
            },
          ],
          count: 1,
          total: 1,
          offset: 0,
          limit: 200,
        });
      }
      if (url.endsWith('/macros') && method === 'GET') {
        return jsonResponse({ macros: storedMacros, count: storedMacros.length });
      }
      if (url.includes('/macros/') && method === 'PUT') {
        storedMacros = [
          ...storedMacros,
          { name: 'Card', object_id: 602, body: 'Card:<#NAME>', length: 12 },
        ];
        return jsonResponse({
          ok: true,
          revision: 5,
          macro: { name: 'Card', object_id: 602, body: 'Card:<#NAME>', length: 12 },
          stats: sampleStats,
        });
      }
      if (url.includes('/macros/Bio') && method === 'DELETE') {
        storedMacros = storedMacros.filter((m) => m.name !== 'Bio');
        return jsonResponse({
          ok: true,
          deleted: 'Bio',
          revision: 6,
          stats: sampleStats,
        });
      }
      if (url.endsWith('/macro/eval') && method === 'POST') {
        const parsed = bodyStr ? (JSON.parse(bodyStr) as { macro_name?: string }) : {};
        if (parsed.macro_name === 'Bio') {
          return jsonResponse({
            ok: true,
            output: '<b>Иван</b>',
            mutated: false,
            revision: 4,
            steps: 12,
            resolved_method: 'Личность_Иван_Bio',
            globals: {},
            result: '',
            errors: [],
            warnings: [],
            stats: sampleStats,
          });
        }
        return jsonResponse({
          ok: true,
          output: '<h3>Rendered</h3>',
          mutated: false,
          revision: 4,
          steps: 24,
          resolved_method: null,
          globals: {},
          result: '',
          errors: [],
          warnings: [],
          stats: sampleStats,
        });
      }
      return jsonResponse({ error: { code: 'NOT_FOUND', message: url } }, 404);
    });

    render(
      <MacroStudio
        kbId="family"
        preset="family"
        currentRevision={4}
        onWorkspaceMutated={mutated}
      />,
    );

    expect(await screen.findByText('Bio')).toBeInTheDocument();

    // Select object context and run OOP library method `Bio`
    fireEvent.change(screen.getByLabelText('Current object context'), {
      target: { value: '483' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Run OOP' }));
    expect(await screen.findByText(/method: Личность_Иван_Bio/)).toBeInTheDocument();

    // Switch to Raw Text view to inspect exact output
    fireEvent.click(screen.getByRole('button', { name: 'Raw Text' }));
    expect(screen.getByTestId('macro-raw-output')).toHaveTextContent('<b>Иван</b>');

    // Switch back to Sandboxed HTML Preview iframe and verify empty sandbox attribute
    fireEvent.click(screen.getByRole('button', { name: /HTML Preview/ }));
    const frame = screen.getByTitle('Sandboxed Abris HTML Preview');
    expect(frame.getAttribute('sandbox')).toBe('');

    // Save a new macro to MACRO\MACRO with If-Match: "4"
    fireEvent.change(screen.getByLabelText('Macro name for DB library'), {
      target: { value: 'Card' },
    });
    fireEvent.click(screen.getByRole('button', { name: /Save to MACRO\\MACRO/ }));
    expect(await screen.findByText(/Saved MACRO\\Card/)).toBeInTheDocument();
    const putCall = calls.find((c) => c.method === 'PUT' && c.url.includes('/macros/Card'));
    expect(putCall?.ifMatch).toBe('"4"');

    // Delete `Bio` macro
    const deleteBtns = screen.getAllByRole('button', { name: 'Delete' });
    fireEvent.click(deleteBtns[0]);
    expect(await screen.findByText(/Deleted MACRO\\Bio/)).toBeInTheDocument();
    expect(mutated).toHaveBeenCalledTimes(2);
  });

  it('displays EXPLAIN ANALYZE plan in SemanticSearch', async () => {
    fetchMock.mockImplementation(async (input) => {
      const url = String(input);
      if (url.includes('/explain')) {
        return jsonResponse({
          expr: 'Брат(Анна, B)',
          relation: 'Брат',
          relation_type: 'VIRT',
          strategy: 'DynamicSchedule',
          selected_slot: null,
          estimated_rows: 2,
          uses_tabling: false,
          clauses: [
            {
              clause_index: 0,
              head: 'Брат(X, Y)',
              recursive: false,
              steps: [
                {
                  order: 1,
                  atom: 'Родитель(X, Z)',
                  kind: 'REAL',
                  strategy: "IndexedLookup(slot 0 'Ребёнок')",
                  priority: 71,
                  estimated_rows: 1,
                  bound_vars: ['X', 'Z'],
                },
              ],
            },
          ],
          recommendations: [],
          analyzed: true,
          actual_rows: 2,
          actual_steps: 9,
          elapsed_us: 45,
        });
      }
      return jsonResponse({ error: { code: 'NOT_FOUND', message: url } }, 404);
    });

    render(
      <MemoryRouter future={{ v7_startTransition: true, v7_relativeSplatPath: true }}>
        <SemanticSearch kbId="family" preset="family" />
      </MemoryRouter>,
    );

    fireEvent.click(screen.getByRole('button', { name: 'Explain Plan' }));
    expect(await screen.findByText(/Strategy: DynamicSchedule/)).toBeInTheDocument();
    expect(screen.getByText(/Actual: 2 row\(s\) · 9 steps · 45 µs/)).toBeInTheDocument();
  });

  it('supports v3.5 Engine Tools (branches, static analysis, embedded tests, SHA-256 chain) in WorkspaceOverview', async () => {
    fetchMock.mockImplementation(async (input, init) => {
      const url = String(input);
      if (url.includes('/branches') && init?.method === 'POST') {
        return jsonResponse(
          {
            ok: true,
            active_branch: 'main',
            branch: {
              name: 'exp',
              parent_branch: 'main',
              base_revision: 1,
              head_revision: 1,
              updated_at: 1700000100,
              active: false,
            },
          },
          201,
        );
      }
      if (url.includes('/branches')) {
        return jsonResponse({
          active_branch: 'main',
          count: 1,
          branches: [
            {
              name: 'main',
              parent_branch: null,
              base_revision: 1,
              head_revision: 1,
              updated_at: 1700000000,
              active: true,
            },
          ],
        });
      }
      if (url.includes('/analysis')) {
        return jsonResponse({
          stratified: true,
          strata: { Родитель: 0, Брат: 0 },
          negative_cycles: [],
          rule_cycles: [],
          conflicts: [],
          edges: [
            {
              from: 'Брат',
              from_kind: 'VR',
              to: 'Родитель',
              edge_kind: 'read',
              negative: false,
            },
          ],
          warnings: [],
        });
      }
      if (url.includes('/tests/run')) {
        return jsonResponse({
          total: 1,
          passed: 1,
          failed: 0,
          results: [{ name: 'TestSmoke', passed: true, message: 'all 1 expectation(s) passed', steps: 2 }],
        });
      }
      if (url.includes('/provenance/verify')) {
        return jsonResponse({
          valid: true,
          checked_entries: 3,
          legacy_entries: 0,
          head_hash: 'abcdef1234567890abcdef1234567890abcdef1234567890abcdef1234567890',
          broken_at_seq: null,
          reason: null,
        });
      }
      if (url.includes('/history')) {
        return jsonResponse({
          id: 'family',
          revision: 1,
          can_undo: false,
          can_redo: false,
          undo_label: null,
          redo_label: null,
          total: 0,
          entries: [],
        });
      }
      if (url.includes('/revisions')) {
        return jsonResponse({ id: 'family', current_revision: 1, revisions: [1] });
      }
      return jsonResponse({ ...sampleWorkspaceDetail, active_branch: 'main' });
    });

    render(<WorkspaceOverview kbId="family" onWorkspaceMutated={vi.fn()} />);
    expect(await screen.findByText('v3.5 Engine Tools')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Analyze Rules' }));
    expect(await screen.findByText(/Stratified: Yes/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Run Tests' }));
    expect(await screen.findByText(/Embedded Tests: 1\/1 passed/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Verify SHA-256 Chain' }));
    expect(await screen.findByText(/SHA-256 Chain: VALID/)).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText('New branch name'), { target: { value: 'exp' } });
    fireEvent.click(screen.getByRole('button', { name: 'Create Branch' }));
    expect(await screen.findByText(/Created branch 'exp'/)).toBeInTheDocument();
  });

  it('renders Stage 9C CQRS Hypertable and Auto-Generated Object Form with Nucleo UI metadata', async () => {
    fetchMock.mockImplementation(async (input) => {
      const url = String(input);
      if (url.includes('/views/class/')) {
        return jsonResponse({
          class_name: 'Person',
          class_categ: 'ITEM',
          parents: [],
          subclasses: ['Employee'],
          columns: [
            {
              key: 'Age\\Who->Years',
              link_name: 'Age',
              link_type: 'REAL',
              subject_aspect: 'Who',
              subject_index: 0,
              target_aspect: 'Years',
              target_index: 1,
              aspect_type: 'UNIQ',
              domain_class: 'INT',
              domain_categ: 'VALUE',
              title: 'Возраст (лет)',
              reverse_title: null,
              mask: '00',
              empty_text: 'Не указан',
              width: 12,
              wide_detail: null,
              is_root_attr: true,
              is_body_attr: false,
              is_class_column: true,
              editable: true,
              arity: 2,
            },
          ],
          rows: [
            {
              object_id: 77,
              name: 'Alice',
              class_name: 'Person',
              value: null,
              cells: {
                'Age\\Who->Years': [
                  {
                    fact_id: 101,
                    object_id: 88,
                    display: '30',
                    raw_value: 30,
                    is_object_ref: false,
                  },
                ],
              },
            },
          ],
          total_rows: 1,
          offset: 0,
          limit: 50,
          has_ui_metadata: true,
        });
      }
      if (url.includes('/views/object/77/form')) {
        return jsonResponse({
          object_id: 77,
          name: 'Alice',
          class_name: 'Person',
          class_categ: 'ITEM',
          value: null,
          root_fields: [
            {
              section: 'root',
              column: {
                key: 'Age\\Who->Years',
                link_name: 'Age',
                link_type: 'REAL',
                subject_aspect: 'Who',
                subject_index: 0,
                target_aspect: 'Years',
                target_index: 1,
                aspect_type: 'UNIQ',
                domain_class: 'INT',
                domain_categ: 'VALUE',
                title: 'Возраст (лет)',
                reverse_title: null,
                mask: '00',
                empty_text: 'Не указан',
                width: 12,
                wide_detail: null,
                is_root_attr: true,
                is_body_attr: false,
                is_class_column: true,
                editable: true,
                arity: 2,
              },
              values: [
                {
                  fact_id: 101,
                  object_id: 88,
                  display: '30',
                  raw_value: 30,
                  is_object_ref: false,
                },
              ],
              candidates: [],
            },
          ],
          body_fields: [],
          other_fields: [],
        });
      }
      return jsonResponse({
        ...sampleWorkspaceDetail,
        classes: [
          {
            id: 10,
            name: 'Person',
            categ: 'ITEM',
            parents: [],
            genlk: null,
            is_nucleo: false,
          },
        ],
      });
    });

    render(<HypertableView kbId="family" onWorkspaceMutated={vi.fn()} />);

    expect(await screen.findByText('CQRS Hypertables & Auto-Generated Forms')).toBeInTheDocument();
    expect(await screen.findByText('Nucleo UI Metadata Active')).toBeInTheDocument();
    expect(await screen.findByText(/Возраст \(лет\)/)).toBeInTheDocument();
    expect(screen.getByText('Alice')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Edit Form' }));
    expect(await screen.findByText('Root Attributes (ROOTATR)')).toBeInTheDocument();
    expect(screen.getByText('MASK: 00')).toBeInTheDocument();
  });

  it('supports Stage 9C DB Custom Primitives and UKIF v1.0 export in WorkspaceOverview', async () => {
    fetchMock.mockImplementation(async (input, init) => {
      const url = String(input);
      if (url.includes('/primitives') && init?.method === 'POST') {
        return jsonResponse(
          {
            ok: true,
            revision: 2,
            primitive: {
              name: 'Tax20',
              inputs: [{ name: 'Amt', domain: 'INT' }],
              output: { name: 'Res', domain: 'INT' },
              multi: false,
              expr: 'round(Amt * 0.2)',
              doc: null,
              version: 1,
              author: null,
              ddl: 'Tax20:PRIMITIVE(IN=(Amt:INT), OUT=Res:INT, EXPR="round(Amt * 0.2)")',
            },
          },
          201,
        );
      }
      if (url.includes('/primitives')) {
        return jsonResponse({ custom: [], builtin: ['ADD'], custom_count: 0, builtin_count: 1 });
      }
      if (url.includes('/ukif')) {
        return jsonResponse({ ukif_version: '1.0', ontology: { classes: [], links: [] } });
      }
      if (url.includes('/branches')) {
        return jsonResponse({ id: 'family', active_branch: 'main', branches: [] });
      }
      if (url.includes('/history')) {
        return jsonResponse({
          id: 'family',
          revision: 1,
          can_undo: false,
          can_redo: false,
          undo_label: null,
          redo_label: null,
          total: 0,
          entries: [],
        });
      }
      if (url.includes('/revisions')) {
        return jsonResponse({ id: 'family', current_revision: 1, revisions: [1] });
      }
      return jsonResponse({ ...sampleWorkspaceDetail, active_branch: 'main' });
    });

    render(<WorkspaceOverview kbId="family" onWorkspaceMutated={vi.fn()} />);
    expect(await screen.findByText('DB Custom Primitives (CUSTOM_PRIMITIVE)')).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText('Custom primitive name'), { target: { value: 'Tax20' } });
    fireEvent.change(screen.getByLabelText('Custom primitive expression'), {
      target: { value: 'round(X * 0.2)' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Save Primitive' }));
    expect(await screen.findByText(/Saved CUSTOM_PRIMITIVE 'Tax20'/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Export UKIF' }));
    expect(await screen.findByText(/Exported UKIF v1.0 JSON/)).toBeInTheDocument();
  });

  it('renders Stage 9D InnovationLab AI2DTab 2D-Matrix, LTL verifier, and NL Rule Compiler', async () => {
    fetchMock.mockImplementation(async (input, init) => {
      const url = String(input);
      if (url.includes('/facts')) {
        return jsonResponse({
          total: 1,
          offset: 0,
          limit: 100,
          facts: [
            {
              id: 7,
              relation: 'Sales',
              args: [
                { object_id: 10, display: 'Alpha', value: null, class_name: 'Product' },
                { object_id: 20, display: 'Q1', value: null, class_name: 'Quarter' },
              ],
            },
          ],
        });
      }
      if (url.includes('/crdt/state')) {
        return jsonResponse({
          workspace_id: 'lab',
          peer_id: 'server-lab',
          clock: 3,
          revision: 2,
          ops: [],
        });
      }
      if (url.includes('/matrix2d')) {
        return jsonResponse({
          row_class: 'Product',
          col_class: 'Quarter',
          cell_link: 'Sales',
          rows: [{ object_id: 10, label: 'Alpha', class_name: 'Product' }],
          cols: [{ object_id: 20, label: 'Q1', class_name: 'Quarter' }],
          cells: {
            '10:20': [
              {
                card_id: 'f7',
                fact_id: 7,
                row_id: 10,
                col_id: 20,
                title: 'Sales(Alpha, Q1)',
                summary: 'Rev=150',
                score_10: 8.6,
                confidence: 0.95,
                linked_fact_count: 2,
                impacted_rules: ['RuleHighRev'],
                attributes: { Rev: '150' },
              },
            ],
          },
          total_cards: 1,
          avg_score_10: 8.6,
        });
      }
      if (url.includes('/temporal/ltl') && init?.method === 'POST') {
        return jsonResponse({
          kind: 'EVENTUALLY',
          satisfied: true,
          checked_timestamps: [100, 150],
          witness_or_counterexample_ts: 150,
          detail: 'Witness found at t=150',
          trace: [
            { timestamp: 100, p_holds: false, q_holds: null },
            { timestamp: 150, p_holds: true, q_holds: null },
          ],
        });
      }
      if (url.includes('/neuro/compile-rule') && init?.method === 'POST') {
        return jsonResponse({
          applied: false,
          report: {
            rule_name: 'RuleGeneratedNL',
            generated_ddl: 'RuleGeneratedNL:RULE(Balance(X, V), LT(V, 100) => Alert(X, "AUTO"))',
            inferred_relations: ['Balance', 'Alert'],
            syntax_ok: true,
            schema_ok: true,
            stratified: true,
            conflicts_count: 0,
            example_results: [],
            all_verified: true,
            warnings: [],
          },
        });
      }
      return jsonResponse({
        ...sampleWorkspaceDetail,
        id: 'lab',
        classes: [
          {
            id: 1,
            name: 'Product',
            categ: 'ITEM',
            parents: [],
            columns: [],
            is_nucleo: false,
          },
          {
            id: 2,
            name: 'Quarter',
            categ: 'ITEM',
            parents: [],
            columns: [],
            is_nucleo: false,
          },
        ],
        links: [
          {
            id: 3,
            name: 'Sales',
            ltype: 'REAL',
            aspects: [],
            keys: [],
            is_nucleo: false,
          },
        ],
      });
    });

    render(<InnovationLab kbId="lab" onWorkspaceMutated={vi.fn()} />);

    // 1. AI2DTab 2D-Matrix card renders score badge and rule impact preview
    expect(await screen.findByText('Sales(Alpha, Q1)')).toBeInTheDocument();
    expect(screen.getByText('8.6/10')).toBeInTheDocument();
    expect(screen.getByText(/RuleHighRev/)).toBeInTheDocument();

    // 2. Switch to Temporal & LTL tab and verify formula
    fireEvent.click(screen.getByRole('tab', { name: 'Temporal & LTL' }));
    fireEvent.change(screen.getByLabelText('LTL predicate P'), {
      target: { value: 'State(Alpha, Active)' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Verify LTL' }));
    expect(await screen.findByText(/EVENTUALLY: SATISFIED/)).toBeInTheDocument();

    // 3. Switch to Neuro-Symbolic & NL Compiler tab and dry-run compile
    fireEvent.click(screen.getByRole('tab', { name: /Neuro-Symbolic/ }));
    fireEvent.click(screen.getByRole('button', { name: /Compile & Verify/ }));
    expect(await screen.findByText(/Gate: ALL VERIFIED/)).toBeInTheDocument();
    expect(screen.getByText(/RuleGeneratedNL:RULE/)).toBeInTheDocument();
  });

  it('renders Stage 10 MatrixGraphWorkbench with synchronized Matrix<->Graph, honest denominators, Verify Gate, and Pairwise Compare', async () => {
    fetchMock.mockImplementation(async (input) => {
      const url = String(input);
      if (url.includes('/branches')) {
        return jsonResponse({
          id: 'spec',
          active_branch: 'main',
          branches: [
            {
              name: 'main',
              parent_branch: null,
              base_revision: 1,
              head_revision: 1,
              updated_at: 100,
              is_active: true,
            },
            {
              name: 'v2',
              parent_branch: 'main',
              base_revision: 1,
              head_revision: 2,
              updated_at: 200,
              is_active: false,
            },
          ],
        });
      }
      if (url.includes('/matrix-graph/project')) {
        return jsonResponse({
          title: 'Component × Component',
          row_class: 'Component',
          col_class: 'Component',
          rows: [
            { object_id: 1, label: 'A_Proxy', class_name: 'Component' },
            { object_id: 2, label: 'B_Http', class_name: 'Component' },
            { object_id: 3, label: 'D_Db', class_name: 'Component' },
          ],
          cols: [
            { object_id: 1, label: 'A_Proxy', class_name: 'Component' },
            { object_id: 2, label: 'B_Http', class_name: 'Component' },
            { object_id: 3, label: 'D_Db', class_name: 'Component' },
          ],
          cells: {
            '1:2': [
              {
                id: 'fact:10',
                fact_id: 10,
                from_id: 1,
                from_label: 'A_Proxy',
                to_id: 2,
                to_label: 'B_Http',
                relation: 'StepFlow',
                action: 'forward_post',
                kind: 'direct',
                status: 'mentioned',
                scope_edition: null,
                scope_version: 'v2',
                role: 'R1',
                condition: null,
                author: 'alice',
                reviewer: 'bob',
                via: [],
                via_edges: [],
                sources: [
                  {
                    file: 'api.php',
                    anchor: 'forward_post()',
                    version: 'v2',
                    content_hash: 'h1',
                    note: null,
                  },
                ],
                observation: null,
                confidence: 1.0,
                position: 0,
                path_warnings: [],
              },
            ],
            '1:3': [
              {
                id: 'derived:ReachesVia:1:3:1',
                fact_id: null,
                from_id: 1,
                from_label: 'A_Proxy',
                to_id: 3,
                to_label: 'D_Db',
                relation: 'ReachesVia',
                action: 'ReachesVia via B_Http',
                kind: 'derived',
                status: 'mentioned',
                scope_edition: null,
                scope_version: 'v2',
                role: 'R1',
                condition: null,
                author: null,
                reviewer: null,
                via: ['B_Http'],
                via_edges: ['fact:10', 'fact:11'],
                sources: [],
                observation: null,
                confidence: 1.0,
                position: 1,
                path_warnings: [],
              },
            ],
          },
          edges: [
            {
              id: 'fact:10',
              fact_id: 10,
              from_id: 1,
              from_label: 'A_Proxy',
              to_id: 2,
              to_label: 'B_Http',
              relation: 'StepFlow',
              action: 'forward_post',
              kind: 'direct',
              status: 'mentioned',
              scope_edition: null,
              scope_version: 'v2',
              role: 'R1',
              condition: null,
              author: 'alice',
              reviewer: 'bob',
              via: [],
              via_edges: [],
              sources: [
                {
                  file: 'api.php',
                  anchor: 'forward_post()',
                  version: 'v2',
                  content_hash: 'h1',
                  note: null,
                },
              ],
              observation: null,
              confidence: 1.0,
              position: 0,
              path_warnings: [],
            },
            {
              id: 'derived:ReachesVia:1:3:1',
              fact_id: null,
              from_id: 1,
              from_label: 'A_Proxy',
              to_id: 3,
              to_label: 'D_Db',
              relation: 'ReachesVia',
              action: 'ReachesVia via B_Http',
              kind: 'derived',
              status: 'mentioned',
              scope_edition: null,
              scope_version: 'v2',
              role: 'R1',
              condition: null,
              author: null,
              reviewer: null,
              via: ['B_Http'],
              via_edges: ['fact:10', 'fact:11'],
              sources: [],
              observation: null,
              confidence: 1.0,
              position: 1,
              path_warnings: [],
            },
          ],
          empty_meaning: 'В выбранном срезе связь не записана (не означает запрет или ошибку)',
          denominator: {
            in_scope: 9,
            discovered: 2,
            direct_count: 1,
            derived_count: 1,
            planned: 2,
            executed: 0,
            measured: 0,
            passed: 0,
            failed: 0,
            unmeasured: 0,
            stale: 0,
            mentioned: 2,
            human_verified: 0,
            coverage_summary: 'нет измерений',
          },
          warnings: [],
        });
      }
      if (url.includes('/matrix-graph/verify')) {
        return jsonResponse({
          reversible_ok: true,
          unique_ids_ok: true,
          unique_anchors_ok: true,
          paths_compatible_ok: true,
          independent_review_ok: true,
          all_ok: true,
          checked_edges: 2,
          checked_anchors: 1,
          errors: [],
          warnings: [],
        });
      }
      if (url.includes('/matrix-graph/compare')) {
        return jsonResponse({
          left_label: 'main',
          right_label: 'v2',
          row_class: 'Component',
          col_class: 'Component',
          left_denominator: {
            in_scope: 9,
            discovered: 2,
            direct_count: 1,
            derived_count: 1,
            planned: 2,
            executed: 1,
            measured: 1,
            passed: 0,
            failed: 1,
            unmeasured: 0,
            stale: 0,
            mentioned: 0,
            human_verified: 0,
            coverage_summary: '0/1',
          },
          right_denominator: {
            in_scope: 9,
            discovered: 2,
            direct_count: 1,
            derived_count: 1,
            planned: 2,
            executed: 1,
            measured: 1,
            passed: 1,
            failed: 0,
            unmeasured: 0,
            stale: 0,
            mentioned: 0,
            human_verified: 0,
            coverage_summary: '1/1',
          },
          match_count: 0,
          improved_count: 1,
          regression_count: 0,
          both_diverged_count: 0,
          unmeasured_count: 0,
          only_left_count: 0,
          only_right_count: 0,
          diffs: [
            {
              cell_key: 'A_Proxy->B_Http:StepFlow:direct',
              from_label: 'A_Proxy',
              to_label: 'B_Http',
              relation: 'StepFlow',
              left_status: 'measured_fail',
              right_status: 'measured_pass',
              left_observation: null,
              right_observation: null,
              verdict: 'improved',
              detail: 'Improved in v2',
            },
          ],
        });
      }
      return jsonResponse({
        ...sampleWorkspaceDetail,
        id: 'spec',
        classes: [
          { id: 1, name: 'Component', categ: 'ITEM', parents: [], columns: [], is_nucleo: false },
        ],
      });
    });

    render(<MatrixGraphWorkbench kbId="spec" onWorkspaceMutated={vi.fn()} />);

    // 1. Honest zero denominator displayed explicitly
    expect(await screen.findByText(/нет измерений/)).toBeInTheDocument();

    // 2. Click derived cell A_Proxy -> D_Db and inspect composite path via B_Http
    fireEvent.click(screen.getByLabelText('Cell A_Proxy to D_Db (1 edges)'));
    expect(await screen.findByText(/A_Proxy → B_Http → D_Db/)).toBeInTheDocument();

    // 3. Click direct cell A_Proxy -> B_Http and inspect SourceAnchor
    fireEvent.click(screen.getByLabelText('Cell A_Proxy to B_Http (1 edges)'));
    expect(await screen.findByText('api.php')).toBeInTheDocument();
    expect(screen.getByText('forward_post()')).toBeInTheDocument();

    // 4. Verify Gate & Pairwise Compare
    fireEvent.click(screen.getByRole('button', { name: 'Verify Gate' }));
    expect(await screen.findByText(/Verify Gate: ALL PASSED/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Compare Branches' }));
    expect(await screen.findByText('improved')).toBeInTheDocument();
  });

  it('Stage 11 TrustGovernanceWorkbench renders Ed25519 actors, enforces Machine->Draft block, and switches 5-level Provenance tabs', async () => {
    let seeded = false;
    fetchMock.mockImplementation(async (input, init) => {
      const url = String(input);
      const method = init?.method ?? 'GET';
      if (url.includes('/trust/demo-seed') && method === 'POST') {
        seeded = true;
        return jsonResponse({
          revision: 5,
          verification: {
            valid: true,
            checked_events: 7,
            valid_signatures: 7,
            invalid_events: [],
            head_hash: 'abcdef0123456789abcdef0123456789',
            actors_count: 4,
            proposals_count: 2,
          },
          demo_seeds: {
            analyst_alice: 'a'.repeat(64),
            ai_extractor: 'b'.repeat(64),
            guardian_bob: 'c'.repeat(64),
            steward_carol: 'd'.repeat(64),
          },
        });
      }
      if (url.includes('/trust/proposals/prop-0002/review') && method === 'POST') {
        const body = JSON.parse(String(init?.body ?? '{}'));
        if (body.reviewer_id === 'ai_extractor') {
          return jsonResponse(
            {
              error: {
                code: 'MACHINE_CANNOT_APPROVE_CANON',
                message: 'Machine actor ai_extractor is forbidden from approving Canon',
              },
            },
            403,
          );
        }
        return jsonResponse({
          revision: 6,
          proposal: {
            id: 'prop-0002',
            title: 'AI Draft',
            ddl: 'Note:CLASS()',
            rationale: 'AI',
            source_anchors: [],
            author_id: 'ai_extractor',
            author_kind: 'machine',
            status: 'canon',
            prior_status_before_appeal: null,
            created_at: 1000,
            author_signature_hex: '11'.repeat(64),
            reviewer_id: 'guardian_bob',
            review_note: 'Verified',
            reviewed_at: 1001,
            review_signature_hex: '22'.repeat(64),
            applied_fact_ids: [12],
            applied_tx_hash: 'tx123',
            appeals: [],
          },
        });
      }
      if (url.includes('/trust/actors')) {
        return jsonResponse({
          actors: seeded
            ? [
                {
                  actor_id: 'ai_extractor',
                  display_name: 'AI Bot',
                  kind: 'machine',
                  role: 'author',
                  public_key_hex: 'aa'.repeat(32),
                  registered_at: 1000,
                  revoked: false,
                  revoked_at: null,
                  revoked_reason: null,
                },
                {
                  actor_id: 'guardian_bob',
                  display_name: 'Bob Guardian',
                  kind: 'human',
                  role: 'guardian',
                  public_key_hex: 'bb'.repeat(32),
                  registered_at: 1000,
                  revoked: false,
                  revoked_at: null,
                  revoked_reason: null,
                },
              ]
            : [],
          count: seeded ? 2 : 0,
          ledger_valid: true,
          head_hash: 'abcdef0123456789',
        });
      }
      if (url.includes('/trust/proposals')) {
        return jsonResponse({
          proposals: seeded
            ? [
                {
                  id: 'prop-0002',
                  title: 'AI Draft Proposal',
                  ddl: 'Note:CLASS()',
                  rationale: 'Extracted by LLM',
                  source_anchors: [],
                  author_id: 'ai_extractor',
                  author_kind: 'machine',
                  status: 'draft',
                  prior_status_before_appeal: null,
                  created_at: 1000,
                  author_signature_hex: '11'.repeat(64),
                  reviewer_id: null,
                  review_note: null,
                  reviewed_at: null,
                  review_signature_hex: null,
                  applied_fact_ids: [],
                  applied_tx_hash: null,
                  appeals: [],
                },
              ]
            : [],
          count: seeded ? 1 : 0,
        });
      }
      if (url.includes('/trust/audit')) {
        return jsonResponse({
          trust_verification: {
            valid: true,
            checked_events: seeded ? 7 : 0,
            valid_signatures: seeded ? 7 : 0,
            invalid_events: [],
            head_hash: 'abcdef0123456789',
            actors_count: seeded ? 2 : 0,
            proposals_count: seeded ? 1 : 0,
          },
          journal_verification: {
            valid: true,
            checked_entries: 1,
            legacy_entries: 0,
            head_hash: 'h1',
            broken_at_seq: null,
            reason: null,
          },
          events: [],
          events_count: 0,
          journal_entries: [],
          journal_count: 0,
        });
      }
      if (url.includes('/provenance/levels') && method === 'POST') {
        return jsonResponse({
          target_kind: 'query',
          target_summary: 'ReachesVia(UI_SaveBtn, D_DbRecord)',
          locale: 'ru',
          verdict: 'VERIFIED_CANON',
          executive: {
            headline: 'Вердикт: VERIFIED_CANON',
            summary: 'Независимая человеческая подпись подтверждена.',
            verdict: 'VERIFIED_CANON',
            confidence_score: 0.94,
            escalation_decision: 'APPROVE',
            signed_by_human_guardian: true,
            has_active_appeal: false,
            recommendations: ['Нарушений не выявлено.'],
          },
          manager: {
            root_trigger: null,
            derived_by_rule: 'RuleIndepReview',
            failed_rule: null,
            failed_contract: null,
            rollback_reason: null,
            rejected_alternatives: [],
            counterfactual_fixes: [],
            governance: null,
            operational_summary: 'Операционный статус: проверено.',
          },
          analyst: {
            confidence_score: 0.94,
            ci_low: 0.89,
            ci_high: 0.99,
            confidence_factors: {
              data_quality: 0.95,
              rule_validity: 0.95,
              model_agreement: 0.92,
              data_freshness: 0.93,
              semantic_coverage: 0.94,
            },
            confidence_source: 'canon',
            temporal: null,
            derivation_trees: [],
            matched_rows: ['X=UI_SaveBtn, Y=D_DbRecord'],
            execution_trace: ['Matched 1 row'],
          },
          evidence: {
            supporting_facts: [
              {
                fact_id: 12,
                relation: 'StepFlow',
                fact_text: 'StepFlow(C_SaveOp, D_DbRecord)',
                epistemic_status: 'human_verified',
                is_applicable_claim: true,
                proposal_id: 'prop-0001',
              },
            ],
            source_anchors: [
              {
                file: 'cases_db.py',
                anchor: 'add_deadline()',
                version: 'v2',
                content_hash: 'sha_db_1',
                note: null,
              },
            ],
            epistemic_warning: null,
            review_rationales: ['Verified by guardian_bob'],
          },
          auditor: {
            bundle_version: 'abrial-audit-v1',
            target_kind: 'query',
            target_summary: 'ReachesVia(UI_SaveBtn, D_DbRecord)',
            verdict: 'VERIFIED_CANON',
            tx_hash: 'tx123',
            trust_ledger_head_hash: 'abcdef0123456789',
            trust_ledger_valid: true,
            checked_signatures: 7,
            ed25519_all_valid: true,
            supporting_fact_digests: [],
            related_trust_events: [],
            bundle_sha256: 'deadbeef'.repeat(8),
            bundle_signer_id: 'steward_carol',
            bundle_signer_pubkey_hex: 'cc'.repeat(32),
            bundle_signature_hex: 'ee'.repeat(64),
            markdown_report: '# Audit',
          },
        });
      }
      return jsonResponse({});
    });

    render(<TrustGovernanceWorkbench kbId="spec-matrix" revision={4} onWorkspaceMutated={vi.fn()} />);

    // 1. Seed Ed25519 demo contour
    fireEvent.click(await screen.findByRole('button', { name: 'Заполнить демо-контур Ed25519' }));
    expect(await screen.findByText(/AI Draft Proposal/)).toBeInTheDocument();

    // 2. Test Machine -> Canon block directly in UI
    fireEvent.click(screen.getByRole('button', { name: 'Тест запрета: ИИ → Canon' }));
    expect(
      await screen.findByText(/Machine actor ai_extractor is forbidden from approving Canon/),
    ).toBeInTheDocument();

    // 3. Switch to 5-Level Provenance tab and verify Executive + Evidence + Auditor tabs
    fireEvent.click(
      screen.getByRole('button', { name: /3\. 5-уровневый Provenance/ }),
    );
    fireEvent.change(screen.getByLabelText('Provenance query expression'), {
      target: { value: 'ReachesVia(UI_SaveBtn, D_DbRecord)' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Построить 5 уровней' }));
    expect(await screen.findByText(/Независимая человеческая подпись подтверждена/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole('tab', { name: /4\. Evidence/ }));
    expect(await screen.findByText('cases_db.py')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('tab', { name: /5\. Auditor/ }));
    expect(await screen.findByText(/ВСЕ ПОДПИСИ Ed25519 ВАЛИДНЫ/)).toBeInTheDocument();
  });

  it('Stage 12 Dialog4Workbench runs 4-beat L1->L2->L3->L4 flow, enforces Machine block, and persists OfflineStore CRDT outbox', async () => {
    offlineStore.resetMemoryFallback();
    await offlineStore.saveWorkspaceSnapshot({
      kbId: 'spec-matrix',
      name: 'Spec Matrix',
      preset: 'spec-matrix',
      ddl: 'Component:CLASS()',
      revision: 3,
      peerId: 'browser-spec-matrix',
      lamportClock: 1,
      lastSyncedAt: Date.now(),
    });
    await offlineStore.enqueueCrdtOp('spec-matrix', {
      op_id: 'browser-spec-matrix#1',
      peer_id: 'browser-spec-matrix',
      lamport_clock: 1,
      kind: 'assert_fact',
      expr: 'TestCheck(UI_SaveBtn, A_Proxy, "retry", "v2", "measured_pass")',
    });
    expect((await offlineStore.getOutboxOps('spec-matrix')).length).toBe(1);

    let seeded = false;
    fetchMock.mockImplementation(async (input, init) => {
      const url = String(input);
      const method = init?.method ?? 'GET';
      const demoState = {
        version: 1,
        rows: ['UI_SaveBtn'],
        cols: ['A_Proxy'],
        avg_score_10: 9.0,
        next_msg_seq: 2,
        next_cell_seq: 1,
        next_action_seq: 1,
        stream: [
          {
            id: 'm-0001',
            speaker: 'human',
            actor_id: 'analyst_alice',
            text: 'Check CSRF retry step',
            timestamp: 1000,
            source_query: null,
            tags: ['brief'],
          },
          {
            id: 'm-0002',
            speaker: 'machine',
            actor_id: 'abrial_engine',
            text: '[FETCH ReachesVia] matched 1 row',
            timestamp: 1001,
            source_query: 'ReachesVia(UI_SaveBtn, D_DbRecord)',
            tags: ['fetch'],
          },
        ],
        cells: [
          {
            cell_id: 'c-0001',
            row_label: 'UI_SaveBtn',
            col_label: 'A_Proxy',
            title: 'AI Draft: UI_SaveBtn -> A_Proxy',
            candidate_ddl: 'TestCheck(UI_SaveBtn, A_Proxy, "assert_csrf", "v2", "measured_pass")',
            note: 'Extracted from L1',
            source_l1_ids: ['m-0001'],
            author_id: 'ai_extractor',
            author_kind: 'machine',
            status: 'planted',
            score_10: 9.0,
            dry_run_ok: true,
            dry_run_error: null,
            linked_proposal_id: null,
            applied_fact_ids: [],
            created_at: 1000,
          },
        ],
        actions: [
          {
            action_id: 'a-0001',
            kind: 'fetch',
            expr: 'ReachesVia(UI_SaveBtn, D_DbRecord)',
            ok: true,
            summary: 'L3 query matched 1 row',
            output_preview: 'TRUE',
            timestamp: 1001,
          },
        ],
      };

      if (url.includes('/dialog4/demo-seed') && method === 'POST') {
        seeded = true;
        return jsonResponse({
          revision: 4,
          dialog4: demoState,
          demo_seeds: { ai_extractor: 'a'.repeat(64), guardian_bob: 'b'.repeat(64) },
        });
      }
      if (url.includes('/dialog4/cells/c-0001/accept') && method === 'POST') {
        const body = JSON.parse(String(init?.body ?? '{}'));
        if (body.reviewer_id === 'ai_extractor') {
          return jsonResponse(
            {
              error: {
                code: 'MACHINE_CANNOT_APPROVE_CANON',
                message: 'Machine actor cannot promote L2 cell to L3 Canon',
              },
            },
            403,
          );
        }
        return jsonResponse({
          revision: 5,
          cell: { ...demoState.cells[0], status: 'accepted_canon', applied_fact_ids: [42] },
          dialog4: {
            ...demoState,
            cells: [{ ...demoState.cells[0], status: 'accepted_canon', applied_fact_ids: [42] }],
          },
        });
      }
      if (url.includes('/crdt/sync') && method === 'POST') {
        return jsonResponse({
          ok: true,
          revision: 6,
          report: {
            local_peer: 'server',
            server_clock: 2,
            applied_count: 1,
            skipped_duplicates: 0,
            conflicts: [],
            delta_for_peer: [],
          },
          stats: sampleStats,
        });
      }
      if (url.includes('/dialog4')) {
        return jsonResponse({
          workspace_id: 'spec-matrix',
          revision: 4,
          dialog4: seeded
            ? demoState
            : {
                version: 1,
                rows: [],
                cols: [],
                avg_score_10: 0,
                next_msg_seq: 0,
                next_cell_seq: 0,
                next_action_seq: 0,
                stream: [],
                cells: [],
                actions: [],
              },
        });
      }
      return jsonResponse({});
    });

    const onToggle = vi.fn();
    render(
      <Dialog4Workbench
        kbId="spec-matrix"
        workspaceName="Spec Matrix"
        preset="spec-matrix"
        revision={3}
        offlineMode={false}
        onToggleOfflineMode={onToggle}
      />,
    );

    // 1. Outbox count loaded from offlineStore (1 op queued)
    expect(await screen.findByRole('button', { name: /Синхронизировать CRDT \(1\)/ })).toBeInTheDocument();

    // 2. Sync CRDT clears outbox to 0
    fireEvent.click(screen.getByRole('button', { name: /Синхронизировать CRDT \(1\)/ }));
    expect(await screen.findByText(/отправлено 1 оп\./)).toBeInTheDocument();
    expect(await screen.findByRole('button', { name: /Синхронизировать CRDT \(0\)/ })).toBeInTheDocument();

    // 3. Seed demo L1-L4 & verify AI -> Canon blocked while Guardian -> Canon succeeds
    fireEvent.click(screen.getByRole('button', { name: 'Заполнить демо L1–L4' }));
    expect(await screen.findByText(/AI Draft: UI_SaveBtn -> A_Proxy/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Тест: ИИ → Canon' }));
    expect(
      await screen.findByText(/Machine actor cannot promote L2 cell to L3 Canon/),
    ).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'ACCEPT → L3 Canon (Guardian)' }));
    expect(await screen.findByText(/утверждена в L3 CANON/)).toBeInTheDocument();
  });

  it('supports Stage 13 Visual Dataflow Rule Builder (Dry-Run + Trust Draft) and Living Documentation Portal', async () => {
    const sampleRuleGraph = {
      kind: 'rule',
      name: 'RuleTransfer',
      priority: 10,
      enabled: true,
      head_args: [],
      nodes: [
        {
          id: 'n1',
          lane: 'lhs',
          quantifier: 'none',
          relation: 'Transfer',
          args: ['From', 'To', 'Amt'],
          arg_roles: [],
          x: 260,
          y: 40,
        },
        {
          id: 'n2',
          lane: 'alt:0',
          quantifier: 'none',
          relation: 'GE',
          args: ['Amt', '0'],
          arg_roles: [],
          x: 510,
          y: 40,
        },
      ],
      edges: [
        { id: 'e1', from_node: 'n1', to_node: 'n2', kind: 'branch_or', label: '=>' },
        { id: 'e2', from_node: 'n1', to_node: 'n2', kind: 'var_binding', label: 'Amt' },
      ],
      canonical_ddl: 'RuleTransfer:RULE(PRIORITY=10; Transfer(From, To, Amt) => GE(Amt, 0))',
      narrative_ru: 'Правило «RuleTransfer» (активно, приоритет 10): проверяет неотрицательную сумму.',
      narrative_en: "Rule 'RuleTransfer' (enabled, priority 10): validates non-negative transfer.",
      mermaid_flowchart: 'flowchart LR\n  n1 --> n2\n',
    };

    const sampleLivingDoc = {
      title: 'Banking Living Spec',
      locale: 'ru',
      generated_at: 1770000000,
      classes_count: 2,
      links_count: 2,
      facts_count: 5,
      rules_count: 2,
      associations_count: 0,
      tests_passed: 2,
      tests_total: 2,
      stratified: true,
      trust_valid: true,
      trust_signatures: 3,
      doc_sha256: 'a'.repeat(64),
      signer_id: 'lead_architect',
      signer_pubkey_hex: 'b'.repeat(64),
      signature_hex: 'c'.repeat(128),
      markdown: '# Banking Living Spec\n\n```mermaid\nflowchart LR\n```\n',
      html: '<!doctype html><html><body><h1>Banking Living Spec</h1></body></html>',
    };

    fetchMock.mockImplementation(async (input, init) => {
      const url = String(input);
      const method = (init?.method ?? 'GET').toUpperCase();

      if (url.includes('/dataflow/compile') && method === 'POST') {
        const body = JSON.parse(String(init?.body ?? '{}'));
        const isRollback = String(body.trigger_expr ?? '').includes('999');
        return jsonResponse({
          workspace_id: 'banking',
          revision: 3,
          graph: sampleRuleGraph,
          preview: {
            compiled_ddl: sampleRuleGraph.canonical_ddl,
            valid: true,
            parse_error: null,
            analysis_warnings: [],
            trigger_expr: body.trigger_expr ?? null,
            committed: !isRollback,
            steps: isRollback ? 2 : 4,
            trace: isRollback ? ['[rollback] GE(-899, 0) failed'] : ['[commit] Transfer ok'],
            trigger_error: isRollback ? 'GE(-899, 0) failed' : null,
          },
        });
      }
      if (url.includes('/dataflow/apply') && method === 'POST') {
        const body = JSON.parse(String(init?.body ?? '{}'));
        if (body.as_draft) {
          return jsonResponse({
            revision: 4,
            mode: 'trust_draft',
            compiled_ddl: sampleRuleGraph.canonical_ddl,
            graph: sampleRuleGraph,
            proposal: {
              id: 'prop-0009',
              title: 'Visual Rule Studio: RuleTransfer',
              status: 'draft',
            },
          });
        }
        return jsonResponse({
          revision: 4,
          mode: 'applied',
          compiled_ddl: sampleRuleGraph.canonical_ddl,
          graph: sampleRuleGraph,
        });
      }
      if (url.includes('/dataflow') && method === 'GET') {
        return jsonResponse({
          workspace_id: 'banking',
          revision: 3,
          graphs: [sampleRuleGraph],
          schema_relations: [{ name: 'Balance', ltype: 'REAL', arity: 2, aspects: ['Acc', 'Amt'] }],
          schema_classes: ['Account'],
        });
      }
      if (url.includes('/docs/generate') && method === 'POST') {
        return jsonResponse(sampleLivingDoc);
      }
      return jsonResponse({});
    });

    render(
      <RuleStudioDocsWorkbench
        kbId="banking"
        workspaceName="Banking Transient Events"
        revision={3}
      />,
    );

    // 1. Visual Dataflow Canvas loads RuleTransfer with SVG canvas and RU narrative
    expect(await screen.findByLabelText('Visual Rule Dataflow Canvas')).toBeInTheDocument();
    expect(await screen.findByText(/проверяет неотрицательную сумму/)).toBeInTheDocument();

    // 2. Run Dry-Run with overdraft trigger -> shows ROLLBACK without mutating KB
    fireEvent.change(screen.getByLabelText('Dry-run trigger expression'), {
      target: { value: 'Transfer(Alice, Bob, 999)' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Блоки → DDL + Dry-Run' }));
    expect(await screen.findByText(/Dry-Run ROLLBACK: GE\(-899, 0\) failed/)).toBeInTheDocument();

    // 3. Submit edited rule as Ed25519 signed Trust Draft
    fireEvent.change(screen.getByLabelText('Trust draft signing passphrase'), {
      target: { value: 'demo-alice-2026' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Отправить в Trust Draft (Ed25519)' }));
    expect(await screen.findByText(/prop-0009/)).toBeInTheDocument();

    // 4. Switch to Living Documentation Portal -> auto-generates sandboxed HTML5 iframe & Markdown
    fireEvent.click(screen.getByRole('tab', { name: 'Living Documentation Portal' }));
    const iframe = await screen.findByTitle('Living Documentation HTML5 Portal Preview');
    expect(iframe).toHaveAttribute('sandbox', '');
    expect(await screen.findByText(/Ed25519 Signed/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Markdown + Mermaid Source' }));
    expect(await screen.findByText(/# Banking Living Spec/)).toBeInTheDocument();
  });

  it('supports Stage 14A external LLM L1->L2 distill bridge and MCP tools/list probe in Dialog4Workbench', async () => {
    fetchMock.mockImplementation(async (input, init) => {
      const url = String(input);
      const method = (init?.method ?? 'GET').toUpperCase();

      if (url.includes('/dialog4/distill-llm') && method === 'POST') {
        return jsonResponse({
          revision: 5,
          provider: 'llm',
          model: 'qwen2.5:7b',
          fallback_used: false,
          planted_count: 1,
          planted_cells: [
            {
              cell_id: 'c-0002',
              row_label: 'Eve',
              col_label: 'Balance',
              title: 'LLM Draft: Eve -> Balance',
              candidate_ddl: 'Eve:Account\nBalance(Eve, 42)',
              note: 'Extracted by Ollama',
              source_l1_ids: ['m-0001'],
              author_id: 'llm_distiller',
              author_kind: 'machine',
              status: 'planted',
              score_10: 9.0,
              dry_run_ok: true,
              dry_run_error: null,
              linked_proposal_id: null,
              applied_fact_ids: [],
              created_at: 1002,
            },
          ],
          warnings: [],
          dialog4: {
            version: 1,
            rows: ['Eve'],
            cols: ['Balance'],
            avg_score_10: 9.0,
            next_msg_seq: 1,
            next_cell_seq: 2,
            next_action_seq: 0,
            stream: [],
            cells: [
              {
                cell_id: 'c-0002',
                row_label: 'Eve',
                col_label: 'Balance',
                title: 'LLM Draft: Eve -> Balance',
                candidate_ddl: 'Eve:Account\nBalance(Eve, 42)',
                note: 'Extracted by Ollama',
                source_l1_ids: ['m-0001'],
                author_id: 'llm_distiller',
                author_kind: 'machine',
                status: 'planted',
                score_10: 9.0,
                dry_run_ok: true,
                dry_run_error: null,
                linked_proposal_id: null,
                applied_fact_ids: [],
                created_at: 1002,
              },
            ],
            actions: [],
          },
        });
      }
      if (url.includes('/mcp') && method === 'POST') {
        return jsonResponse({
          jsonrpc: '2.0',
          id: 1,
          result: {
            tools: [
              { name: 'abrial_query', description: 'Query KB' },
              { name: 'abrial_dialog4_plant', description: 'Plant L2 Draft' },
            ],
          },
        });
      }
      if (url.includes('/dialog4')) {
        return jsonResponse({
          workspace_id: 'banking',
          revision: 4,
          dialog4: {
            version: 1,
            rows: [],
            cols: [],
            avg_score_10: 0,
            next_msg_seq: 0,
            next_cell_seq: 0,
            next_action_seq: 0,
            stream: [],
            cells: [],
            actions: [],
          },
        });
      }
      return jsonResponse({});
    });

    render(
      <Dialog4Workbench
        kbId="banking"
        workspaceName="Banking"
        preset="banking"
        revision={4}
        offlineMode={false}
        onToggleOfflineMode={vi.fn()}
      />,
    );

    fireEvent.click(await screen.findByRole('button', { name: 'Дистиллировать через LLM (Draft)' }));
    expect(await screen.findByText(/LLM-дистилляция \(llm, qwen2\.5:7b\): создано 1 L2 Machine Draft/)).toBeInTheDocument();
    expect(await screen.findByText(/LLM Draft: Eve -> Balance/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Проверить MCP tools/list' }));
    expect(await screen.findByText('abrial_dialog4_plant')).toBeInTheDocument();
  });

  it('supports Stage 14B WAL checkpoint, SQLite/PostgreSQL export, and signed backup restore in WorkspaceOverview', async () => {
    const sampleWalStatus = {
      workspace_id: 'family',
      backend: 'wal_disk',
      persistent: true,
      revision: 3,
      wal_frames: 2,
      wal_bytes: 512,
      last_lsn: 4,
      last_checkpoint_lsn: 2,
      last_checkpoint_rev: 2,
      last_checkpoint_ts: 1700000000,
      chain_valid: true,
      corrupt_frames: 0,
      torn_tail_bytes: 0,
      total_revisions_saved: 3,
      snapshot_sha256: 'a'.repeat(64),
      storage_bytes: 2048,
    };

    fetchMock.mockImplementation(async (input, init) => {
      const url = String(input);
      const method = (init?.method ?? 'GET').toUpperCase();
      if (url.includes('/storage/status')) {
        return jsonResponse(sampleWalStatus);
      }
      if (url.includes('/storage/checkpoint') && method === 'POST') {
        return jsonResponse({
          ok: true,
          checkpoint: {
            version: 1,
            last_checkpoint_lsn: 4,
            last_checkpoint_rev: 3,
            last_checkpoint_ts: 1700000100,
            head_frame_hash: 'b'.repeat(64),
            snapshot_sha256: 'a'.repeat(64),
          },
          status: { ...sampleWalStatus, wal_frames: 0, last_checkpoint_lsn: 4 },
        });
      }
      if (url.includes('/storage/export-sql')) {
        return jsonResponse({
          dialect: 'sqlite',
          workspace_id: 'family',
          revision: 3,
          classes_rows: 2,
          links_rows: 3,
          objects_rows: 7,
          facts_rows: 7,
          rules_rows: 0,
          trust_events_rows: 0,
          dialog4_cells_rows: 0,
          sql_sha256: 'c'.repeat(64),
          sql: 'PRAGMA journal_mode = WAL;\nBEGIN TRANSACTION;\nCOMMIT;\n',
        });
      }
      if (url.includes('/storage/backup') && method === 'POST') {
        return jsonResponse({
          format: 'abrial-backup-v1',
          workspace_id: 'family',
          workspace_name: 'Family',
          preset: 'family',
          strict_v16: false,
          revision: 3,
          exported_at: 1700000200,
          bundle_sha256: 'd'.repeat(64),
          signer_id: 'ops_lead',
          signer_pubkey_hex: 'e'.repeat(64),
          signature_hex: 'f'.repeat(128),
          canonical_ddl: 'A:CLASS()\n',
          trust: {},
          dialog4: { version: 1, rows: [], cols: [], avg_score_10: 0, next_msg_seq: 0, next_cell_seq: 0, next_action_seq: 0, stream: [], cells: [], actions: [] },
          journal: [],
        });
      }
      if (url.includes('/storage/restore-backup') && method === 'POST') {
        return jsonResponse({
          ok: true,
          revision: 4,
          verified_sha256: 'd'.repeat(64),
          ed25519_verified: true,
          status: { ...sampleWalStatus, revision: 4, wal_frames: 0 },
        });
      }
      if (url.includes('/history')) {
        return jsonResponse({ id: 'family', revision: 3, can_undo: false, can_redo: false, undo_label: null, redo_label: null, total: 0, entries: [] });
      }
      return jsonResponse({ ...sampleWorkspaceDetail, revision: 3 });
    });

    render(<WorkspaceOverview kbId="family" onWorkspaceMutated={vi.fn()} />);

    fireEvent.click(await screen.findByRole('tab', { name: 'Storage & WAL' }));
    expect(await screen.findByText('wal_disk')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'WAL Checkpoint' }));
    expect(await screen.findByText(/WAL Checkpoint выполнен: LSN #4/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Сгенерировать SQLite WAL (.sql)' }));
    expect(await screen.findByText(/PRAGMA journal_mode = WAL;/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Создать крипто-бэкап' }));
    expect(await screen.findByText(/Ed25519 подписан/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Проверить и восстановить из Backup' }));
    expect(await screen.findByText(/Восстановлено из проверенного бэкапа \(rev #4/)).toBeInTheDocument();
  });

  it('supports Stage 14C document ingest drift alert, cartridge catalog install, export and verification', async () => {
    const samplePack = {
      format: 'abrial-cartridge-v1',
      cartridge_id: 'regulatory-compliance',
      name: 'Regulatory & Legal Document Applicability Audit',
      version: '1.0.0',
      domain: 'legal_compliance',
      description: 'Enforces Mentioned != Applicable separation',
      author: 'Abrial Core Team',
      tags: ['compliance', 'documents'],
      default_matrix_row_class: 'RegDocument',
      default_matrix_col_class: 'RegClause',
      schema_and_rules_ddl: 'RegDocument:CLASS()\n',
      sample_queries: ['RegMention(D, C, E, V, S)'],
      sample_dialog4_prompts: [],
      created_at: 1770000000,
      pack_sha256: 'a'.repeat(64),
      signer_id: 'abrial_official',
      signer_pubkey_hex: 'b'.repeat(64),
      signature_hex: 'c'.repeat(128),
    };

    fetchMock.mockImplementation(async (input, init) => {
      const url = String(input);
      const method = (init?.method ?? 'GET').toUpperCase();
      if (url.includes('/cartridges/catalog')) {
        return jsonResponse({ count: 1, cartridges: [samplePack] });
      }
      if (url.includes('/ingest/document') && method === 'POST') {
        return jsonResponse({
          revision: 5,
          report: {
            filename: 'architecture_spec.md',
            detected_format: 'markdown',
            version: 'v2',
            mode: 'draft_l2',
            document_sha256: 'd'.repeat(64),
            sections_count: 1,
            candidates_count: 1,
            planted_l2_count: 1,
            asserted_facts_count: 0,
            changed_anchors_count: 1,
            total_marked_stale: 2,
            sections: [
              {
                anchor: 'access-audit-architecture',
                heading: 'Access & Audit Architecture',
                line_start: 1,
                line_end: 3,
                content_hash: '1122334455667788',
                excerpt: 'ApiGateway delegates to AuthService',
                mentions: ['ApiGateway', 'REQ-01'],
              },
            ],
            candidates: [
              {
                row_label: 'Access_Audit_Architecture',
                col_label: 'REQ_01',
                relation: 'Mentions',
                anchor: 'access-audit-architecture',
                content_hash: '1122334455667788',
                candidate_ddl: 'Mentions(Access_Audit_Architecture, REQ_01, "Access", "v2", "mentioned")',
                note: 'Mention in Access & Audit Architecture (status=mentioned)',
              },
            ],
            planted_l2_cell_ids: ['c-0001'],
            changed_anchors: [
              {
                file: 'architecture_spec.md',
                anchor: 'access-audit-architecture',
                old_hash: '0000111122223333',
                new_hash: '1122334455667788',
                affected_direct_count: 1,
                affected_derived_count: 1,
                marked_stale_count: 2,
              },
            ],
            warnings: [],
          },
          dialog4: {
            version: 1,
            rows: [],
            cols: [],
            avg_score_10: 0,
            next_msg_seq: 1,
            next_cell_seq: 1,
            next_action_seq: 0,
            stream: [],
            cells: [],
            actions: [],
          },
        });
      }
      if (url.includes('/cartridges/install') && method === 'POST') {
        return jsonResponse({
          revision: 6,
          dry_run: false,
          report: {
            cartridge_id: 'regulatory-compliance',
            name: 'Regulatory & Legal Document Applicability Audit',
            version: '1.0.0',
            pack_sha256: 'a'.repeat(64),
            ed25519_verified: true,
            classes_loaded: 2,
            links_loaded: 2,
            rules_loaded: 1,
            facts_loaded: 3,
            tests: {
              total: 1,
              passed: 1,
              failed: 0,
              results: [{ name: 'TestIndepGuardian', passed: true, message: 'ok', steps: 2 }],
            },
          },
        });
      }
      if (url.includes('/cartridges/export') && method === 'POST') {
        return jsonResponse(samplePack);
      }
      if (url.includes('/cartridges/verify') && method === 'POST') {
        return jsonResponse({
          valid: true,
          cartridge_id: 'regulatory-compliance',
          name: samplePack.name,
          version: '1.0.0',
          domain: 'legal_compliance',
          pack_sha256: 'a'.repeat(64),
          ed25519_verified: true,
          signer_id: 'abrial_official',
          signer_pubkey_hex: 'b'.repeat(64),
        });
      }
      return jsonResponse({});
    });

    const onMutated = vi.fn();
    render(
      <CartridgeIngestWorkbench
        kbId="spec-matrix-pilot"
        workspaceName="Spec Matrix"
        revision={4}
        onWorkspaceMutated={onMutated}
      />,
    );

    fireEvent.click(await screen.findByRole('button', { name: 'Загрузить документ (Ingest)' }));
    expect(await screen.findByText(/Обнаружен дрейф SourceAnchor/)).toBeInTheDocument();
    expect((await screen.findAllByText(/access-audit-architecture/)).length).toBeGreaterThanOrEqual(
      3,
    );

    fireEvent.click(screen.getByRole('tab', { name: /Предметные картриджи/ }));
    expect(
      await screen.findByText('Regulatory & Legal Document Applicability Audit'),
    ).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Установить в KB' }));
    expect(await screen.findByText(/TestIndepGuardian/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Экспортировать картридж' }));
    expect(await screen.findByText(/Ed25519 подписан/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: /Проверить SHA-256/ }));
    expect(await screen.findByText(/Проверка пройдена \(VALID\)/)).toBeInTheDocument();
    expect(onMutated).toHaveBeenCalled();
  });

  it('supports Stage 15 two-stage Code Scan (Scope-Grep -> Structural Capture -> KB Ingest)', async () => {
    fetchMock.mockImplementation(async (input, init) => {
      const url = String(input);
      const method = (init?.method ?? 'GET').toUpperCase();
      if (url.includes('/cartridges/catalog')) {
        return jsonResponse({ count: 4, cartridges: [] });
      }
      if (url.includes('/code/grep-scope') && method === 'POST') {
        return jsonResponse({
          pattern: '@GetMapping|@PostMapping',
          ignore_case: false,
          exclude_comments: false,
          files_scanned: 2,
          files_matched: 2,
          total_hit_lines: 4,
          false_positive_comment_hits: 2,
          matches: [
            {
              path: 'OrdersController.kt',
              language: 'kotlin',
              content_sha256: 'a'.repeat(64),
              hit_lines: [6, 13],
              comment_only_lines: [6],
              enclosing_scopes: ['OrdersController'],
              rendered_context: '   9 │ class OrdersController {\n  13 █     @PostMapping("/api/v1/orders")\n',
            },
          ],
        });
      }
      if (url.includes('/code/structural-match') && method === 'POST') {
        return jsonResponse({
          files_scanned: 2,
          stage1_raw_candidates: 6,
          stage2_confirmed_matches: 4,
          rejected_false_positives: 2,
          false_positive_reduction_pct: 33,
          rag_fallback_recommended: false,
          macro_or_dynamic_warnings: [
            'billing_worker.go:9: DYNAMIC_ROUTE_LOOP — dynamic route registration detected',
          ],
          matches: [
            {
              rule_id: 'kotlin-spring-endpoint',
              category: 'rest_endpoint',
              language: 'kotlin',
              file: 'OrdersController.kt',
              line: 13,
              enclosing_scope: 'OrdersController',
              anchor: 'OrdersController#L13',
              snippet_sha256: '1234567890abcdef',
              captures: {
                METHOD: 'POST',
                PATH: '/api/v1/orders',
                HANDLER: 'createOrder',
                SERVICE: 'OrdersController',
              },
              raw_line: '@PostMapping("/api/v1/orders")',
              context_preview: '',
              warnings: [],
            },
          ],
        });
      }
      if (url.includes('/ingest/code') && method === 'POST') {
        return jsonResponse({
          revision: 7,
          report: {
            version: 'v1',
            mode: 'draft_l2',
            planted_l2_count: 4,
            asserted_facts_count: 0,
            changed_anchors_count: 0,
            planted_l2_cell_ids: ['c-0001'],
            changed_anchors: [],
            warnings: [],
            scan: {
              files_scanned: 2,
              stage1_raw_candidates: 6,
              stage2_confirmed_matches: 4,
              rejected_false_positives: 2,
              false_positive_reduction_pct: 33,
              rag_fallback_recommended: false,
              macro_or_dynamic_warnings: [],
              matches: [],
            },
          },
          dialog4: {
            version: 1,
            rows: [],
            cols: [],
            avg_score_10: 0,
            next_msg_seq: 1,
            next_cell_seq: 1,
            next_action_seq: 0,
            stream: [],
            cells: [],
            actions: [],
          },
        });
      }
      return jsonResponse({});
    });

    const onMutated = vi.fn();
    render(
      <CartridgeIngestWorkbench
        kbId="spec-matrix-pilot"
        workspaceName="Spec Matrix"
        revision={6}
        onWorkspaceMutated={onMutated}
      />,
    );

    fireEvent.click(await screen.findByRole('tab', { name: /Code Scan/ }));
    fireEvent.click(screen.getByRole('button', { name: 'Стадия 1: Scope-Grep' }));
    expect(
      await screen.findByText(/Попаданий в комментарии\/строки \(FP\): 2/),
    ).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Стадия 2: Structural Capture' }));
    expect(await screen.findByText(/Отброшено FP: 2 \(33%\)/)).toBeInTheDocument();
    expect(await screen.findByText(/DYNAMIC_ROUTE_LOOP/)).toBeInTheDocument();
    expect(await screen.findByText(/\$PATH=\/api\/v1\/orders/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Стадия 3: Загрузить в KB' }));
    expect(await screen.findByText(/Загружено в KB \(rev #7\)/)).toBeInTheDocument();
    expect(onMutated).toHaveBeenCalled();
  });

  it('supports Stage 16 4-Stage Pipeline Macro presets, execution timeline, and Abris macro report', async () => {
    const samplePreset = {
      format: 'abrial-pipeline-v1',
      pipeline_id: 'ecom-4stage-rest-kafka',
      title: 'E-com REST -> Kafka 4-Stage Pipeline',
      description: 'Full 4-stage pipeline demo',
      domain: 'code_reverse_engineering',
      tags: ['4-stage', 'macro'],
      files: [],
      steps: [
        { id: 's1', stage_label: 'Стадия 1 · grep-ast', title: 'Scope-Grep', op: 'code_grep_scope', params: {} },
        { id: 's5', stage_label: 'Стадия 5 · Abris Macro', title: 'Abris Report', op: 'eval_abris_macro', params: {} },
      ],
    };

    fetchMock.mockImplementation(async (input, init) => {
      const url = String(input);
      const method = (init?.method ?? 'GET').toUpperCase();
      if (url.includes('/cartridges/catalog')) {
        return jsonResponse({ count: 4, cartridges: [] });
      }
      if (url.includes('/pipelines/presets')) {
        return jsonResponse({ count: 1, pipelines: [samplePreset] });
      }
      if (url.includes('/pipeline/run') && method === 'POST') {
        return jsonResponse({
          revision: 9,
          dry_run: false,
          report: {
            pipeline_id: 'ecom-4stage-rest-kafka',
            title: 'E-com REST -> Kafka 4-Stage Pipeline',
            domain: 'code_reverse_engineering',
            dry_run: false,
            all_ok: true,
            steps_total: 2,
            steps_ok: 2,
            steps_warn: 0,
            steps_error: 0,
            mutated_kb: true,
            recommended_matrix_row_class: 'CodeService',
            recommended_matrix_col_class: 'CodeKafkaTopic',
            report_sha256: 'e'.repeat(64),
            macro_output: '=== Abris 1 Macro Report: OrdersController -> Topic_orders_created ===',
            compiled_markdown: '# Report\n',
            compiled_html: '<!doctype html><html></html>',
            steps: [
              {
                id: 's1',
                stage_label: 'Стадия 1 · grep-ast',
                title: 'Scope-Grep',
                op: 'code_grep_scope',
                status: 'ok',
                summary: 'Found 2 comment FPs',
                mutated_kb: false,
                metrics: { comment_fp_hits: '2' },
                output: {},
                preview_text: '13 █ @PostMapping("/api/v1/orders")',
              },
              {
                id: 's5',
                stage_label: 'Стадия 5 · Abris Macro',
                title: 'Abris Report',
                op: 'eval_abris_macro',
                status: 'ok',
                summary: 'Rendered Abris macro report',
                mutated_kb: true,
                metrics: { macro_name: 'Ecom4StageAuditDoc' },
                output: {},
                preview_text: '=== Abris 1 Macro Report: OrdersController -> Topic_orders_created ===',
              },
            ],
          },
        });
      }
      return jsonResponse({});
    });

    const onMutated = vi.fn();
    render(
      <CartridgeIngestWorkbench
        kbId="spec-matrix-pilot"
        workspaceName="Spec Matrix"
        revision={8}
        onWorkspaceMutated={onMutated}
      />,
    );

    fireEvent.click(await screen.findByRole('tab', { name: /Pipeline Macro/ }));
    expect(await screen.findByText('E-com REST -> Kafka 4-Stage Pipeline')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Запустить в KB' }));
    expect(await screen.findByText(/Итог конвейера:/)).toBeInTheDocument();
    expect(
      (await screen.findAllByText(/Abris 1 Macro Report: OrdersController/)).length,
    ).toBeGreaterThanOrEqual(1);
    expect(onMutated).toHaveBeenCalled();
  });

  it('supports Stage 17 Formal Audit (Dual-Axis), Source Faithfulness review, and Lean 4 export', async () => {
    const sampleAudit = {
      scope_expr: null,
      kernel_valid: true,
      kernel_status: 'KERNEL_VALID_WITH_AXIOMS',
      source_faithfulness_status: 'PARTIAL_OR_DISCREPANCY',
      overall_verdict: 'KERNEL_VALID_WITH_AXIOMS | PARTIAL_OR_DISCREPANCY',
      stratified: true,
      tests_passed: 2,
      tests_total: 2,
      tests_failed: 0,
      total_facts_audited: 5,
      proven_facts_count: 3,
      megatheorem_axioms_count: 1,
      unverified_leaves_count: 1,
      stale_leaves_count: 0,
      refuted_leaves_count: 0,
      aligned_claims_count: 1,
      discrepancy_count: 1,
      audit_sha256: 'a'.repeat(64),
      axioms: [
        {
          fact_id: 42,
          relation: 'PaperDep',
          fact_display: 'PaperDep(Theorem_MainConvergence, Lemma_SpectralBound, "megatheorem")',
          foundation_kind: 'megatheorem_axiom',
          raw_status: 'megatheorem',
          source_anchor: 'deepmind_paper.pdf#thm-3.2-spectral',
          lean_axiom_name: 'megatheorem_PaperDep_42',
        },
      ],
      discrepancies: [
        {
          claim_id: 'Claim_SpectralBound',
          source_file: 'deepmind_paper.pdf',
          source_anchor: 'thm-3.2-spectral',
          author_id: 'ai_formalizer',
          auditor_id: 'math_auditor_elena',
          verdict: 'dropped_condition',
          note: 'Specialized to finite-dimensional space',
          warning: 'Translation discrepancy — not automatically a source paper error.',
        },
      ],
      derived_claims: [],
      warnings: ['Proof footprint depends on 1 @[megatheorem]/axiom assumption(s).'],
    };

    fetchMock.mockImplementation(async (input, init) => {
      const url = String(input);
      const method = (init?.method ?? 'GET').toUpperCase();
      if (url.includes('/cartridges/catalog')) {
        return jsonResponse({ count: 5, cartridges: [] });
      }
      if (url.includes('/formal/audit') && method === 'POST') {
        return jsonResponse(sampleAudit);
      }
      if (url.includes('/formal/faithfulness') && method === 'POST') {
        return jsonResponse(
          {
            revision: 11,
            entry: {
              claim_id: 'Claim_MainConvergence',
              source_file: 'deepmind_paper.pdf',
              source_anchor: 'thm-4.1-main',
              author_id: 'ai_formalizer',
              auditor_id: 'human_math_auditor',
              verdict: 'dropped_condition',
              note: 'Recorded note',
              warning: 'Translation discrepancy recorded.',
            },
            audit: { ...sampleAudit, discrepancy_count: 2 },
          },
          201,
        );
      }
      if (url.includes('/formal/export-lean4')) {
        return jsonResponse({
          workspace_id: 'spec-matrix-pilot',
          module_name: 'Abrial_spec_matrix_pilot',
          revision: 11,
          lean_version: '4.14.0',
          no_sorry: true,
          classes_exported: 3,
          links_exported: 4,
          facts_exported: 6,
          rules_exported: 2,
          megatheorem_axioms_count: 1,
          discrepancy_count: 2,
          lean_sha256: 'b'.repeat(64),
          yaml_sha256: 'c'.repeat(64),
          signer_id: 'formal_auditor',
          signer_pubkey_hex: 'd'.repeat(64),
          signature_hex: 'e'.repeat(128),
          lean_code: 'namespace Abrial_spec_matrix_pilot\ntheorem abrial_export_well_formed : True := trivial\nend Abrial_spec_matrix_pilot\n',
          formalization_yaml: 'schema: abrial-formalization-v1\npaperlib_compatible: true\n',
        });
      }
      return jsonResponse({});
    });

    const onMutated = vi.fn();
    render(
      <CartridgeIngestWorkbench
        kbId="spec-matrix-pilot"
        workspaceName="Spec Matrix"
        revision={10}
        onWorkspaceMutated={onMutated}
      />,
    );

    fireEvent.click(await screen.findByRole('tab', { name: /Formal Audit & Lean 4/ }));
    expect(await screen.findByText('KERNEL_VALID_WITH_AXIOMS')).toBeInTheDocument();
    expect(screen.getByText('PARTIAL_OR_DISCREPANCY')).toBeInTheDocument();
    expect(screen.getByText('megatheorem_PaperDep_42')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Записать проверку соответствия' }));
    expect(await screen.findByText(/Записана проверка соответствия для Claim_MainConvergence/)).toBeInTheDocument();
    expect(onMutated).toHaveBeenCalled();

    fireEvent.click(screen.getByRole('button', { name: 'Сгенерировать Lean 4 + YAML' }));
    expect(await screen.findByText(/abrial_export_well_formed : True := trivial/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'formalization.yaml' }));
    expect(await screen.findByText(/schema: abrial-formalization-v1/)).toBeInTheDocument();
  });

  it('supports Stage 18 Google A2UI 1.0 multi-catalog renderer, bidirectional RPC, and INVALID_FUNCTION_CALL guard', async () => {
    const sampleSurface = {
      protocolVersion: '1.0',
      mimeType: 'application/a2ui+json',
      surfaceId: 'abrial-spec-matrix-pilot-overview',
      preset: 'overview',
      workspaceId: 'spec-matrix-pilot',
      title: 'Abrial Workspace spec-matrix-pilot — Live Dry-Run Surface',
      catalogs: ['a2ui.basic', 'abrial.semantic'],
      surfaceSha256: 'f'.repeat(64),
      signerId: 'abrial_kernel',
      signerPubkeyHex: 'a'.repeat(64),
      signatureHex: 'b'.repeat(128),
      messages: [
        {
          version: '1.0',
          createSurface: {
            surfaceId: 'abrial-spec-matrix-pilot-overview',
            title: 'Abrial Workspace spec-matrix-pilot — Live Dry-Run Surface',
            catalogIds: ['a2ui.basic', 'abrial.semantic'],
          },
        },
        {
          version: '1.0',
          updateComponents: {
            surfaceId: 'abrial-spec-matrix-pilot-overview',
            components: [
              {
                id: 'root',
                component: 'Column',
                '@catalogId': 'a2ui.basic',
                properties: {},
                children: ['dry_btn', 'dry_ind'],
              },
              {
                id: 'dry_btn',
                component: 'Button',
                '@catalogId': 'a2ui.basic',
                properties: {
                  label: 'Dry-Run Against Active RULEs',
                  '@call': {
                    catalogId: 'abrial.semantic',
                    name: 'abrial.dryRunFact',
                    arguments: { ddl: { '@path': '/dryRun/ddl' } },
                  },
                },
              },
              {
                id: 'dry_ind',
                component: 'RuleDryRunIndicator',
                '@catalogId': 'abrial.semantic',
                properties: {
                  status: { '@path': '/dryRun/status' },
                  summary: { '@path': '/dryRun/summary' },
                },
              },
            ],
          },
        },
        {
          version: '1.0',
          updateDataModel: {
            surfaceId: 'abrial-spec-matrix-pilot-overview',
            path: '/',
            value: {
              dryRun: { ddl: 'Flow(A, B)', status: 'ready', summary: 'Ready for dry-run' },
              secrets: { localSignerPassphrase: 'host-secret' },
            },
          },
        },
      ],
      redactedAgentDataModel: {
        dryRun: { ddl: 'Flow(A, B)', status: 'ready', summary: 'Ready for dry-run' },
        secrets: '[REDACTED_HOST_ONLY]',
      },
    };

    fetchMock.mockImplementation(async (input, init) => {
      const url = String(input);
      const method = (init?.method ?? 'GET').toUpperCase();
      if (url.includes('/cartridges/catalog')) {
        return jsonResponse({ count: 5, cartridges: [] });
      }
      if (url.includes('/a2ui/catalogs')) {
        return jsonResponse({
          protocolVersion: '1.0',
          mimeType: 'application/a2ui+json',
          count: 2,
          catalogs: [
            {
              protocolVersion: '1.0',
              catalogId: 'a2ui.basic',
              title: 'Basic',
              description: 'Basic UI',
              components: [],
              functions: [
                {
                  name: 'openUrl',
                  description: 'Open URL',
                  allowedCallers: 'rendererOnly',
                  requiresUserActivation: true,
                  mutatesKb: false,
                  hostOnlySecrets: false,
                },
              ],
            },
          ],
        });
      }
      if (url.includes('/a2ui/surface') && method === 'POST') {
        return jsonResponse(sampleSurface);
      }
      if (url.includes('/a2ui/rpc') && method === 'POST') {
        const body = JSON.parse(String(init?.body ?? '{}')) as { caller?: string };
        if (body.caller === 'agent') {
          return jsonResponse(
            {
              revision: 12,
              ok: false,
              error_code: 'INVALID_FUNCTION_CALL',
              envelope: {
                version: '1.0',
                rendererFunctionResponse: {
                  surfaceId: 'abrial-spec-matrix-pilot-overview',
                  callId: 'atk',
                  ok: false,
                  error: {
                    code: 'INVALID_FUNCTION_CALL',
                    message: 'Caller agent forbidden from abrial.acceptL3Canon',
                  },
                },
              },
            },
            403,
          );
        }
        return jsonResponse({
          revision: 12,
          ok: true,
          mutated: false,
          envelope: {
            version: '1.0',
            agentFunctionResponse: {
              surfaceId: 'abrial-spec-matrix-pilot-overview',
              callId: 'ok-1',
              ok: true,
              result: { dry_run_ok: true, status: 'ok', summary: 'DRY-RUN COMMITTED (1 rule step)' },
              updateDataModel: {
                surfaceId: 'abrial-spec-matrix-pilot-overview',
                path: '/dryRun',
                value: {
                  ddl: 'Flow(A, B)',
                  status: 'ok',
                  summary: 'DRY-RUN COMMITTED (1 rule step)',
                },
              },
            },
          },
        });
      }
      return jsonResponse({});
    });

    render(
      <CartridgeIngestWorkbench
        kbId="spec-matrix-pilot"
        workspaceName="Spec Matrix"
        revision={12}
        onWorkspaceMutated={vi.fn()}
      />,
    );

    fireEvent.click(await screen.findByRole('tab', { name: /A2UI 1\.0/ }));
    expect(
      await screen.findByText(/Живой рендер A2UI 1\.0: Abrial Workspace spec-matrix-pilot/),
    ).toBeInTheDocument();

    // 1. Live bidirectional RPC updates surface dataModel without LLM round-trip
    fireEvent.click(screen.getByRole('button', { name: 'Dry-Run Against Active RULEs' }));
    expect(
      (await screen.findAllByText(/DRY-RUN COMMITTED \(1 rule step\)/)).length,
    ).toBeGreaterThanOrEqual(1);

    // 2. Simulated LLM attack calling rendererOnly acceptL3Canon -> blocked with 403 INVALID_FUNCTION_CALL
    fireEvent.click(
      screen.getByRole('button', {
        name: 'Атака LLM: callRendererFunction(abrial.acceptL3Canon)',
      }),
    );
    expect((await screen.findAllByText(/INVALID_FUNCTION_CALL/)).length).toBeGreaterThanOrEqual(1);

    // 3. Server-side redaction inspector shows [REDACTED_HOST_ONLY]
    fireEvent.click(screen.getByRole('button', { name: /Server-Side Redaction/ }));
    expect(await screen.findByText(/\[REDACTED_HOST_ONLY\]/)).toBeInTheDocument();
  });
});
