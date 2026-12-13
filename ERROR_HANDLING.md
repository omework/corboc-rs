# Corbo — Gestion des erreurs

## 1. Principes

La gestion des erreurs repose sur des valeurs typées et des branchements explicites. Le compilateur prend en charge la composition des types d'erreurs et les transformations syntaxiques nécessaires à leur propagation.

Le modèle de propriété reste applicable sans exception supplémentaire : transfert, exclusivité, restitution et destruction suivent les règles définies dans `OWNERSHIP.md`.

## 2. Annotation `#(?)`

L'opérateur `?` est générique. Il ne dépend pas d'une connaissance particulière de `Option` ou de `Result` dans le compilateur.

- L'annotation `#(?)` est réservée aux enums à exactement deux variants.
- Un seul variant porte cette annotation.
- Le variant annoté déclenche le contrôle de flux.
- Le variant non annoté fournit la valeur à extraire.
- Les enums plus complexes sont traitées avec un `match` ordinaire.

Exemples (syntaxe illustrative) :

```corbo
enum Option<T> {
    Some(T),
    #(?)
    None,
}

enum Result<T, E> {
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

`Error` est le seul type cumulatif du langage. Sa composition est gérée par le compilateur, et non déclarée manuellement par le développeur.

```corbo
fn load_config() -> Result<Config, Error> {
    let file = open_file()?;
    let content = read_file(file)?;
    return Ok(parse_config(content)?);
}
```

Si les opérations peuvent respectivement propager `FileError`, `ReadError` et `ParseError`, le compilateur détermine conceptuellement l'union suivante :

```text
FileError | ReadError | ParseError
```

Les unions d'erreurs propagées sont composées et normalisées sans doublons. Le développeur n'a pas à créer une enum intermédiaire ni à écrire des conversions artificielles.

Cette accumulation est statique : elle décrit les erreurs possibles, et non une collection d'erreurs simultanément produites à l'exécution.

## 5. Chaîne causale

Une erreur contient une valeur typée et éventuellement une erreur à son origine.

Représentation conceptuelle, indépendante du layout mémoire définitif :

```corbo
struct Error {
    type: /* union cumulative gérée par le compilateur */,
    from: Option<Error>,
}
```

`from` désigne le maillon suivant d'une liste chaînée causale. Une indirection mémoire est nécessaire pour représenter cette structure récursive.

```text
ConfigError
  from: ReadError
          from: IOError
                  from: None
```

Le compilateur gère les types possibles de `type` ainsi que ceux des causes accessibles via `from`. La normalisation des unions ne doit pas supprimer les informations causales.

Cette chaîne n'est pas une call stack : elle ne contient pas automatiquement toutes les fonctions traversées. Une propagation avec `?` transmet l'erreur existante sans imposer l'ajout d'un maillon.

Pour contextualiser une erreur, le développeur peut utiliser un `match`, construire explicitement une nouvelle erreur et renseigner `from` avec l'erreur d'origine. Aucune syntaxe supplémentaire n'est nécessaire.

## 6. Accès ciblé aux erreurs

Les API recherchent un type dans l'erreur principale puis récursivement dans ses causes. Le développeur n'a pas besoin de connaître tous les types de l'union cumulative.

### `with<T>(callback)` — consultation

```corbo
error.with<IOError>(|err| {
    log(err);
});
```

Si le type recherché existe, la closure reçoit temporairement la valeur originale, sans clonage. Elle doit la restituer. L'acquisition et la restitution sont encapsulées dans l'API ; `retain` sur cette valeur n'est pas autorisé.

Si le type n'existe pas, la closure n'est pas exécutée.

### `of<T>()` — récupération

```corbo
let err = error.of<IOError>();
```

Retourne une `Option<T>` : `Some` contient une valeur clonée et indépendante ; `None` indique l'absence du type recherché. Le résultat appartient définitivement à l'appelant, sans obligation de restitution à la chaîne causale.

Le coût du clonage est donc associé au choix explicite de l'API de récupération. Le clonage doit respecter les garanties ordinaires de Corbo ; cette API ne permet pas de contourner les restrictions sur la duplication de handles.

## 7. Acquisition dynamique et `Mow`

`Mow` (Multi Own) est le smart pointer monothread combinant la coexistence de plusieurs handles et l'acquisition exclusive de la valeur. Il encapsule les mécanismes dynamiques d'accès et de restitution.

La gestion des erreurs réutilise cette abstraction pour accéder à un maillon déterminé dynamiquement. Le compilateur n'a pas besoin de connaître statiquement sa profondeur dans la chaîne.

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

Les principes de gestion des erreurs sont validés. Les exemples utilisent une syntaxe illustrative et ne constituent pas une grammaire définitive.

Les détails suivants restent à préciser pendant la formalisation ou l'implémentation, sans remettre en cause les principes :

- éventuelle annotation distincte `#(error)` (évoquée, non arrêtée) ;
- représentation mémoire des unions cumulatives et des maillons ;
- signatures exactes des API et contraintes de clonabilité ;
- comportement de la recherche lorsque plusieurs maillons portent le même type (première occurrence proposée) ;
- algorithme d'inférence et traitement des instanciations génériques récursives.

Aucune mécanique supplémentaire de contextualisation ou de propagation n'est requise à ce stade.
