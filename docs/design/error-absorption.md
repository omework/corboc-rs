# Deferred cumulative Error design

Status: recorded design, not the current language implementation contract.
Automatic absorption, implicit from conversion, causal-chain execution and
unpublished-result promotion are deferred by the user's latest decision.
The current contract is [ERROR_HANDLING.md](../../ERROR_HANDLING.md).

## Shared result-placement discussion

These ideas are retained for further design work, without implementing relocation:

- Result storage can be planned in a surviving caller scope before child calls.
  Physical placement, current ownership and identifier association are distinct.
  The callee can own a value constructed in a caller reservation until return.
- Association with the caller identifier follows successful completion and
  transfer. A temporary result must not outlive released storage.
- A possible shared primitive could promote an unpublished outgoing result
  before its caller association. It must not be specific to Error.
- Constructing directly in the final destination already respects stable storage.
  Relocating an existing value needs a separate proof: address exposure, internal
  bindings, external acquisitions, overlap, cleanup and reservation lifetimes
  cannot be inferred merely from the absence of a caller identifier.
- The proposed eligibility checklist and the distinction between never-named and
  no-surviving-binding remain deferred. No new rule or primitive is enabled.
- An alternative discussed was compacting results as call scopes unwind. Cleanup
  must precede storage release; source bytes cannot be read after release.
- Disabling absorption does not itself solve physical placement of custom
  converted errors. Explicit ordinary error construction remains subject to the
  existing shared ownership and memory planner.

## Proposed shared promotion eligibility, deferred

The working checklist discussed before deferral required all of the following.
It is retained for review, not adopted as an operational rule:

1. A complete valid outgoing value, selected by successful ownership validation.
2. Only storage created by the closing invocation or its descendants is movable;
   caller inputs and pre-existing acquired storage remain fixed.
3. No surviving external binding anchors that storage. Whether any historical
   local binding should disqualify it, or only surviving/publication bindings,
   was not settled. Caller association alone is not a relocation proof.
4. No unaccounted observable address: addrof, native exposure and runtime
   registration can preserve an address after the source identifier disappears.
5. Every internal compiler binding can be rebased, external targets remain fixed,
   and every surviving view/acquisition/restitution link remains valid.
6. The destination covers the full lifetime and concrete layout, bounds,
   alignment, capacities, forbidden tails and independent-storage separation.
7. A typed copy schedule covers only initialized active data. Overlap requires
   an overlap-safe schedule; inactive payload and uncommitted spare capacity
   cannot be read as if they were initialized objects.
8. Finalize ending locals while keeping the result alive, perform any relocation
   and rebasing before releasing old storage, then transfer/associate the result.
   No extra constructor, clone, conversion or clean runs as a promotion effect.
9. Missing proof declines promotion and retains a valid existing plan, or reports
   unresolved placement. No hidden indirection or allocation is substituted.

The user's simpler proposed protocol places the result before associating its
caller identifier. Direct final-destination construction already fits that
protocol. Extending it to physical relocation remains deferred together with
cumulative errors and implicit from selection.

## Cumulative representation retained for future work

The previously selected design below remains a record of the discussion. It does
not authorize implicit conversions or a linked-payload fallback in today's pipeline.

# Corbo — Gestion des erreurs

## 1. Principes

La gestion des erreurs repose sur des valeurs typées et des branchements explicites. Le compilateur prend en charge la composition des types d'erreurs et les transformations syntaxiques nécessaires à leur propagation.

Le modèle de propriété reste applicable sans exception supplémentaire : transfert,
exclusivité, restitution et destruction suivent `RULES_REVISION.md`,
`RULES_REVISION_IMPLICATIONS.md` et `ASSIGNMENT_OPERATORS_REVISION.md`.

`Error` fait partie de l’interface standard et nécessite un import explicite :

```corbo
use std::Error;
```

Il n’est pas introduit implicitement dans chaque module. Le compilateur compose
les types d’erreurs comme décrit ci-dessous. Cette décision ne transforme pas les
enums ordinaires d’erreurs des modules en types cumulatifs.

## 2. Annotation `#(?)`

L'opérateur `?` est générique. Il ne dépend pas d'une connaissance particulière de `Option` ou de `Result` dans le compilateur.

- L'annotation `#(?)` est réservée aux enums à exactement deux variants.
- Un seul variant porte cette annotation.
- Le variant annoté déclenche le contrôle de flux.
- Le variant non annoté fournit la valeur à extraire.
- Les enums plus complexes sont traitées avec un `match` ordinaire.

Exemples :

```corbo
#(type:T)
enum Option {
    Some(T),
    #(?)
    None,
}

#(type:T)
#(type:E)
enum Result {
    Ok(T),
    #(?)
    Err(E),
}
```

## 3. Opérateur `?`

| Expression | Action si le variant annoté est rencontré |
|---|---|
| `expression?` | Propagation automatique vers l'appelant |
| `expression?.continue` | Passage à l'itération suivante |
| `expression?.break` | Sortie de la boucle |
| `expression?.return` | Retour sans valeur |
| `expression?.return(value)` | Retour avec la valeur spécifiée |

Dans tous les cas, le variant non annoté fournit la valeur extraite et l'exécution se poursuit normalement.

```corbo
for item in items {
    let value = find(item)?.continue;
    process(value);
}
```

La valeur de `?.return(value)` n'est évaluée que lorsque le variant annoté est rencontré.

Le compilateur vérifie la compatibilité du retour pour `?` et `?.return`, la validité des branchements et le respect des obligations de propriété et de restitution sur chaque chemin.

L'utilisation de `?` reste facultative. Un `match` permet de traiter explicitement les variants, notamment pour produire une autre erreur.

## 4. Type cumulatif `Error`

### 4.1 Erreurs des packages et enveloppe cumulative

Chaque package peut déclarer et exposer ses propres types d'erreurs ordinaires,
par exemple une enum `Error`, `FileError` ou une structure `ParseError`. Ces
types conservent leur identité, notamment leur package et leurs arguments
génériques. Ils ne deviennent pas eux-mêmes des unions cumulatives.

`std::Error` est le seul type cumulatif du langage. Dans une signature telle que
`Result<R, std::Error>`, il demande au compilateur de générer la représentation
des erreurs possibles. Le corps peut retourner des valeurs d'erreurs concrètes
déjà déclarées ; le compilateur les enveloppe en conservant la valeur originale
et son type. Le développeur ne déclare pas manuellement l'union résultante.

```corbo
use std::{Result, Error};

fn load_config() Result<Config, Error> {
    let file = open_file()?;
    let content = read_file(file)?;
    return Result::Ok(parse_config(content)?);
}
```

Si les opérations peuvent respectivement propager `FileError`, `ReadError` et `ParseError`, le compilateur détermine conceptuellement l'union suivante :

```text
FileError | ReadError | ParseError
```

Les unions d'erreurs propagées sont composées et normalisées sans doublons. Le développeur n'a pas à créer une enum intermédiaire ni à écrire des conversions artificielles.

Cette accumulation est statique : elle décrit les erreurs possibles, et non une collection d'erreurs simultanément produites à l'exécution.

### 4.2 Conversions automatiques

Dans une fonction ou méthode retournant `Result<R, std::Error>` :

- `?` sur un résultat dont le variant d'erreur contient une erreur concrète
  produit automatiquement l'enveloppe cumulative correspondante ;
- `return Result::Err(erreur_concrete);` bénéficie de la même conversion ;
- une valeur déjà enveloppée dans `std::Error` est propagée en conservant son
  payload et sa chaîne causale, sans enveloppe ni maillon supplémentaire imposé.

Ces conversions ne demandent aucune implémentation de `from`, aucun trait et
aucune annotation particulière sur les erreurs des packages. L'annotation
`#(?)` reste celle du variant qui commande la propagation ; elle ne marque pas
les types d'erreurs contenus dans ce variant.

### 4.3 Personnalisation par `from`

`from` appartient au type d'erreur métier externe et reçoit le type d'erreur
interne comme argument. Conceptuellement, `OuterError::from(inner)` produit
une `OuterError`. `?` utilise cette conversion lorsqu'elle est applicable au
type d'erreur attendu. Les contrats ordinaires des paramètres et du retour
restent applicables.

Il ne s'agit pas d'une surcharge de la fabrication interne de `std::Error`.
L'enveloppe cumulative fournit le fallback lorsque le type d'erreur attendu
est `std::Error`. Une signature concrète `Result<R, OuterError>` reste fermée :
une erreur interne différente exige une conversion `OuterError::from` compatible.
Sans cette conversion, la propagation est refusée. Le compilateur n'élargit pas
implicitement cette signature concrète ; le développeur choisit explicitement
`Result<R, std::Error>` pour autoriser l'enveloppement cumulatif automatique.

`from` est le seul point de conversion personnalisable retenu ; aucune surcharge
de `with<T>` ou `of<T>` n'est prévue. Aucun trait n'est introduit. Les règles
exactes de sélection, notamment plusieurs sources possibles, restent à formaliser.

## 5. Chaîne causale

L'enveloppe générée contient logiquement la valeur d'erreur concrète courante
et, éventuellement, une erreur précédente conservée comme cause. Les termes
payload ou reason désignent la valeur courante ; la source causale désigne
l'erreur précédente. Les noms définitifs des champs et l'API de construction
restent à préciser.

Le schéma suivant décrit cette relation logique, pas une déclaration récursive
inline ni un layout mémoire sélectionné :

```text
ConfigError
  cause: ReadError
           cause: IOError
                    cause: aucune
```

Le compilateur gère les types possibles du payload ainsi que ceux des causes.
La normalisation des unions ne doit pas supprimer les informations causales.

Cette chaîne n'est pas une call stack : elle ne contient pas automatiquement toutes les fonctions traversées. Une propagation avec `?` transmet l'erreur existante sans imposer l'ajout d'un maillon.

Un appelant peut traiter l'erreur, la propager ou produire une erreur de domaine
plus spécifique en conservant l'erreur précédente comme cause :

```corbo
return Result::Err(Error::new(ConfigError::Invalid, cause));
```

`Error::new(reason, cause)` acquiert définitivement ses deux arguments et
retourne la chaîne enrichie. `cause` est une valeur `std::Error` existante ;
`reason` est une nouvelle erreur concrète. Le constructeur ajoute `reason` à
la fin de la séquence de `cause`, en conserve le backing et retourne la
possession de la chaîne. Il ne clone pas les payloads, n'alloue pas une chaîne
de remplacement et ne convertit pas une obligation de restitution en
possession définitive. Les règles ordinaires de `retain` restent applicables.

Cet enrichissement est explicite. Une conversion `OuterError::from(inner)`
n'ajoute pas automatiquement une seconde possession de `inner` comme cause ;
son implémentation détermine ce qui est conservé. La méthode mutante
`error.context(reason)` n'est pas retenue. Aucun appel obligatoire à une méthode
`from` par type d'erreur n'est nécessaire au fonctionnement de `?`.

### 5.1 Représentation validée : séquence d'une enum générée

Pour un programme compilé, le compilateur maintient une unique enum générée
dont chaque variant contient inline un type concret absorbé. L'identité des
types inclut leur déclaration, leur package et leurs arguments génériques ;
deux types portant le même nom ne sont pas confondus. Cette enum n'inclut pas
une nouvelle variante pour chaque appel ou chaque occurrence d'une cause.

La valeur `std::Error` possède une séquence croissante de cette enum :

```text
GeneratedErrorValue = FileError(FileError)
                    | ReadError(ReadError)
                    | ConfigError(ConfigError)
                    | ...

std::Error { chain: [GeneratedErrorValue] }

chain = [ FileError(...) | ReadError(...) | ConfigError(...) ]
          origine                         erreur courante
```

Toutes les valeurs `std::Error` du programme partagent cette représentation.
Chaque élément a un discriminant et un payload inline ; sa taille et son
alignement découlent du layout commun de l'enum, notamment du plus grand
payload possible. Il n'y a pas de binding vers un payload externe ni de lien
cause dans chaque élément. La séquence conserve les occurrences répétées d'un
même type : la normalisation statique de l'union ne déduplique pas la chaîne.

L'erreur courante est le dernier élément. Ajouter un contexte ajoute un élément
à la fin ; rechercher une erreur parcourt les éléments en sens inverse.
Propager une enveloppe existante transfère sa séquence sans l'aplatir, la
dupliquer ni ajouter un élément. Une enveloppe produite à partir d'une erreur
concrète seule commence avec un élément.

La séquence utilise les réservations bornées ordinaires : sa longueur
initialisée peut croître dans sa capacité fixée à la création. Elle ne
réalloue pas en déplaçant des éléments vivants. Les accès, le dépassement de
capacité fatal, la finalisation des éléments et la libération de la région
suivent les primitives partagées des séquences. Le descripteur conserve
l'adresse de backing et la longueur, pas une copie de la limite de région.

Cette représentation ne permet aucun déplacement implicite d'une erreur déjà
vivante. Le placement doit prévoir son emplacement inline ou établir un
transfert autorisé par le modèle existant ; sinon, le compilateur signale le
blocage. Ni les obligations de restitution ni les restrictions `read`/`send`
des payloads ne sont effacées par leur enveloppement.

Les layouts stockés restent finis. Une récursion inline non bornée n'est pas
cassée par un pointeur implicite ; la frontière explicite de séquence possède
son backing selon les règles ordinaires.

### 5.2 Placement anticipé dans la portée appelante

Le stockage physiquement inline est confirmé. Le planificateur mémoire résout
les destinations avant la construction ; il ne remplace pas un payload par un
binding externe lorsque son placement demande du travail supplémentaire.

La portée appelante qui doit posséder le résultat réserve avant l'appel le
descripteur Error et son backing de séquence. Les appels intermédiaires
transportent cette destination via les ressources et l'ABI internes du
compilateur. Chaque raison est construite directement dans son emplacement
d'enum planifié. Au retour, le transfert définitif change la possession du
descripteur et de la région ; il ne déplace ni le descripteur ni les payloads.
Le callee garde la propriété des valeurs jusqu'au transfert effectif.

Le graphe non récursif peut fournir un besoin de stockage fini à préparer dans
la portée du premier appelant. Il faut compter les constructions et ajouts
réels : une propagation `?` n'ajoute pas une raison, et une boucle peut produire
plusieurs ajouts à une même profondeur d'appel. Les chaînes indépendantes qui
coexistent gardent des réservations distinctes. Les branches peuvent partager
des emplacements seulement sous une preuve ordinaire de non-coexistence.

La réservation précède les constructions et les appels enfants ; elle reste
virtuelle et ne commet pas les pages de payload. Le plan transporte des
emplacements bornés, leur layout et les dépendances nécessaires pour les
initialiser. Publier un nouvel élément augmente la longueur seulement après
sa construction complète. Des emplacements préparés ne sont pas des éléments
initialisés et ne créent pas de trous dans la séquence publiée.

Les séquences gardent leurs capacités configurées et leurs forbidden tails.
Les boucles/récursions n'autorisent ni déplacement, ni chaîne liée implicite,
ni capacité illimitée. La validation de propriété et le placement restent des
étapes distinctes ; le planificateur consomme les preuves sauvegardées.

## 6. Accès ciblé aux erreurs

Les API recherchent un type dans l'erreur principale puis récursivement dans ses
causes. La première correspondance dans cet ordre est retenue. Le développeur
n'a pas besoin de connaître tous les types de l'union cumulative.

`with<T>` et `of<T>` suffisent pour cet accès ciblé. Aucune méthode statique
supplémentaire `is<T>` n'est retenue.

### `with<T>(callback)` — consultation

```corbo
error.with<IOError>(|err| {
    log(err);
});
```

Si le type recherché existe, la closure reçoit temporairement la valeur originale
avec un contrat `read`, sans clonage. Elle doit la restituer. L'acquisition et la
restitution sont encapsulées dans l'API ; `retain` sur cette valeur n'est pas autorisé.

Si le type n'existe pas, la closure n'est pas exécutée.

### `of<T>()` — récupération

```corbo
let err = error.of<IOError>();
```

Retourne une `Option<T>` : `Some` contient une valeur clonée et indépendante ; `None` indique l'absence du type recherché. Le résultat appartient définitivement à l'appelant, sans obligation de restitution à la chaîne causale.

Le coût du clonage est donc associé au choix explicite de l'API de récupération.
Il repose sur le `clone(self: read) T` fourni par le développeur, sans notion de
trait Copy. Le clonage doit
respecter les garanties ordinaires de Corbo ; cette API ne permet pas de
contourner les restrictions sur la duplication de handles ou les obligations
conservées par la valeur d'origine.

## 7. Acquisition dynamique et `Mow`

`Mow` (Multi Own) est le smart pointer monothread combinant la coexistence de plusieurs handles et l'acquisition exclusive de la valeur. Il encapsule les mécanismes dynamiques d'accès et de restitution.

La chaîne d'erreurs utilise désormais la séquence de l'enum générée décrite en
section 5.1. Elle n'exige pas un `Mow` par maillon. La recherche dynamique
sélectionne un élément par son discriminant, sous les contrats ordinaires
d'acquisition exclusive et de restitution.

Les variantes de consultation sans duplication et de récupération par clonage s'appliquent également à l'API de `Mow`.

Les allocations de Corbo utilisent les pools (`A<T>` pour une allocation à propriétaire unique). `Mow` répond ici au besoin d'accès et de restitution, et non à une obligation de partager tous les maillons de la chaîne.

Les détails internes de `Mow`, y compris les opérations nécessitant `unchecked`, doivent préserver l'exclusivité et la restitution obligatoire.

## 8. Inférence des erreurs par le compilateur

Le compilateur considère uniquement les sorties possibles d'une fonction :

- les erreurs explicitement retournées ;
- les erreurs propagées par `?` ;
- les causes conservées dans les erreurs retournées.

Une erreur entièrement traitée localement, sans être retournée ni conservée comme cause, ne contribue pas au type cumulatif de sortie.

Les boucles et la récursion ne changent pas cette règle. Le compilateur analyse les sorties possibles et n'accumule pas une nouvelle alternative pour chaque itération ou appel récursif.

Pour les dépendances circulaires, une stratégie d'implémentation consiste à résoudre les ensembles de types jusqu'à stabilisation, lorsque l'ensemble des types concrets est fini.

```text
Error(a) = IOError | Error(b)
Error(b) = NetworkError | Error(a)

Résolution :
Error(a) = IOError | NetworkError
Error(b) = IOError | NetworkError
```

La résolution des dépendances statiques ne doit pas être confondue avec la chaîne causale construite à l'exécution.

## 9. État de la spécification

Sont validés : l'import explicite de `std::Error`, les erreurs ordinaires des
packages, leur enveloppement et leur composition par le compilateur, les
conversions automatiques pour `?` et les retours d'erreurs, la personnalisation
optionnelle par `from` uniquement, et la recherche récursive par `with<T>` et
`of<T>`. Aucune annotation distincte `#(error)` n'est requise pour être absorbé.

Restent à clarifier avant une implémentation complète :

1. **`from`** : sélection entre plusieurs conversions de l'erreur métier
   externe et contrat de conservation des causes lors d'un mapping. Le fallback
   automatique est réservé à une destination `std::Error`.

La construction d'une chaîne est validée : `Error::new(reason, cause)` ajoute
une raison concrète à la séquence possédée de la cause et retourne le résultat.
La représentation physique est validée en section 5.1 : une enum générée
commune et une séquence croissante de valeurs inline. Son intégration dans
les ressources de chaque stage reste à implémenter et vérifier ; ce statut ne
constitue pas une validation du pipeline source-to-binary.

L'algorithme d'inférence doit mettre en œuvre les règles déjà définies de
composition et de normalisation, notamment pour les dépendances récursives.
Ce travail technique ne constitue pas une nouvelle règle de langage à choisir.

Le noyau d'équations d'ensembles d'erreurs et sa publication transactionnelle
dans `Program::error_sets()` sont implémentés et testés. Il conserve les types
concrets, les contextes génériques et les liens de provenance, et résout les
cycles jusqu'au plus petit point fixe. Voir
[le contrat technique](../stages/67-error-inference.md).

La résolution canonique de l'interface, le typage des absorptions depuis les
appels et `?`, la collecte des seeds concrètes et l'enum générée sont branchés
dans l'analyse des types. Les shapes, layouts et marqueurs send consomment les
cas sauvegardés. La propagation des ensembles exacts vers chaque sortie reste
à compléter. Les conversions métier `OuterError::from` ont une couverture native.

La construction de la séquence, `Error::new`, `with`/`of` et leur exécution native
restent à implémenter. Le placement anticipé du descripteur et des payloads
inline dans la portée appelante est confirmé en section 5.2 ; l'extension du
planificateur est un travail d'implémentation, pas une décision de
représentation encore en attente. Aucun fallback lié n'est adopté.
La std ne fournit pas encore d'API Error exécutable ; ses enums d'erreurs
ordinaires ne constituent pas une implémentation de ce modèle. Voir
[le contrat des conversions et leurs limites](../stages/68-error-conversions.md).
