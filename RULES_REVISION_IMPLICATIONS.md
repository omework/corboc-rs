# Corbo — Implications du modèle Zero Ref

Révision du 14 décembre 2026. Référentiel : `RULES_REVISION.md`. Les exemples utilisent une syntaxe illustrative, non une nouvelle grammaire normative. Les mécanismes de bibliothèque et les décisions d'implémentation ne sont pas des règles core.

Les affectations suivent désormais `ASSIGNMENT_OPERATORS_REVISION.md`, qui
remplace les anciennes conventions des exemples.

## 1. Labels et affectations (CORE-01 à CORE-04)

```corbo
struct Counter { value: u32; }
let a = Counter { value: 5 };
{
    let b := a;
    {
        let c := b;
        c.value = 42;
    } // b réactivé
} // a réactivé, champ value à 42
```

Pour ces valeurs composites, la pile conceptuelle est `a → b → c`, puis `a → b`, puis `a`. Seul le sommet est actif. La pile n'a pas nécessairement de représentation à l'exécution. L’opérateur `:=` établit ces acquisitions temporaires. L’opérateur `=` transfère définitivement une valeur non copiable ; son effet respecte les restrictions de retain et ne réactive pas la source consommée. Une déclaration exige une initialisation ; l'auto-affectation reste interdite.

Pour les primitifs scalaires, l'initialisation et l'affectation avec `=` copient automatiquement le contenu : `let x = y` crée une valeur indépendante et ne masque pas y. Cette copie n'est pas un transfert de propriété de la valeur source. Avec `:=`, un scalaire est acquis temporairement et reste soumis à restitution.

Une modification du contenu d'un label actif est distincte de l'acquisition d'un autre label. Pour un scalaire, `x = 42` et `x = y` modifient le contenu sous le contrat courant de x. Pour une valeur composite, `x = y` termine la possession courante de x, puis transfère définitivement une source y éligible. `x := y` ne peut pas remplacer une position x déjà initialisée.

### Réaffectation entre labels composites

```corbo
let a = Counter { value: 1 };
let b = Counter { value: 2 };
{
    let x := a;
    x = b;
    // a est réactivé ; b est définitivement indisponible ; x possède sa valeur
} // x nettoie/détruit sa valeur ; b ne se réactive pas
```

La réaffectation composite suit les étapes suivantes :

1. Si x détenait temporairement sa valeur précédente, cette valeur est restituée à sa destination et le label précédent est réactivé. L'intégrité requise doit être rétablie avant cette restitution.
2. Si x possédait définitivement sa valeur précédente, celle-ci est nettoyée puis détruite avant le remplacement.
3. x acquiert définitivement la valeur de b, si b est une source éligible. b devient définitivement indisponible.
4. À la fin de x, sa nouvelle valeur est nettoyée puis détruite ; b ne se réactive pas. Les obligations indépendantes contenues dans cette valeur restent conservées.

La réaffectation composite ne copie aucun contenu et n'efface aucune obligation. Les labels utilisés doivent être actifs ; les règles d'intégrité et de durée de vie restent applicables. L'ordre des restitutions respecte leurs dépendances.

## 2. Appels, blocs et retours (CORE-02 à CORE-04)

```corbo
fn update(b: u32) {
    b = 42;
}
let a = 5;
update(a);
// a vaut maintenant 42
```

Le passage d'argument est une acquisition temporaire analogue au shadowing, y compris pour un primitif scalaire. La copie automatique des affectations ne s'applique pas aux arguments ni aux retours. Ici b acquiert temporairement a ; `b = 42` modifie son contenu sous cette obligation, puis la restitution réactive a avec la valeur 42. Les blocs acquièrent les valeurs extérieures utilisées selon les mêmes contrats. `read` interdit la modification, y compris via des appels imbriqués ; il ne rend pas l'accès partagé. `read` et `retain` restent combinables.

Le retour emporte les valeurs possédées par son résultat. Les valeurs locales définitivement possédées qu'il emporte sont automatiquement retain ; les obligations extérieures restent actives. Pas de second opérateur return ni d'annotation de lifetime. Un paramètre reçu temporairement ne devient pas retain parce qu'il est incorporé au résultat.

Une affectation scalaire au site d'appel peut ensuite copier le contenu du résultat retourné. Cette copie est une opération de l'affectation, non du return ; l'acquisition temporaire du résultat est restituée après la copie et la nouvelle valeur ne reçoit pas ses attaches.

### Retour conditionnel et destination de restitution

Dans cet exemple, Item est un type composite :

```corbo
fn choose(flag: bool, a: Item, b: Item) Item {
    if flag {
        return a;
    }
    return b;
}

let selected = choose(flag, left, right);
```

Si a est retourné, selected acquiert temporairement la valeur de left et doit la lui restituer. right est réactivé lors de la sortie de choose. Si b est retourné, les rôles sont inversés. Le paramètre temporaire retourné ne devient pas définitivement possédé.

Le résultat conserve sa provenance de restitution effective. Au site d'appel, les paramètres sont résolus vers les emplacements de l'appelant ; les labels intermédiaires qui disparaissent sont contournés. Ainsi, selected doit restituer à left ou à right, selon le chemin réellement exécuté, et non à un paramètre disparu.

Cette destination est résolue statiquement lorsque c'est possible. Sinon, le choix effectif est transporté à l'exécution avec l'acquisition, afin de restituer à la destination exacte. Le propriétaire choisi reste indisponible pendant l'acquisition ; l'autre est réactivé à la fin de l'appel. La destination effective ne peut être détruite ni invalidée avant la restitution. Les contrôles de disponibilité et de durée de vie suivent la politique générale de vérification.

### Constructeur

```corbo
fn create() -> Container {
    let data = Vector::new();
    return Container { data: data };
}
```

Le résultat emporte la valeur locale data. Le label local disparaît ; la responsabilité définitive appartient au résultat. Les champs ne sont plus implicitement retain : leur acquisition suit les règles ordinaires.

### Résultat composite et obligations par composant

Un résultat peut réunir des valeurs définitivement possédées et plusieurs acquisitions temporaires. Dans cet exemple, Item est un type composite :

```corbo
fn pack(a: Item, b: Item) Package {
    let local = Item::new();
    return Package {
        first: a,
        second: b,
        own: local
    };
}

let package = pack(left, right);
```

Après le retour, le suivi distingue les composants suivants :

| Composant | Propriété et restitution |
| --- | --- |
| package.first | Acquisition temporaire ; restitution à left |
| package.second | Acquisition temporaire ; restitution à right |
| package.own | Propriété définitive ; local est automatiquement retain lors du retour |

Le statut de propriété et la provenance de restitution sont conservés par composant. Les labels de paramètres et de variables locales qui disparaissent sont contournés selon les règles de retour. Un unique statut temporaire ou définitif pour l'ensemble du résultat ne suffit pas à décrire ses composants.

Lors de la destruction finale de package, ses composants temporairement acquis sont restitués à leurs destinations respectives ; ses composants définitivement possédés sont nettoyés et détruits. Les dépendances de restitution et l'intégrité requise restent applicables. La simple fin d'une acquisition temporaire de package restitue le composite entier, sans détruire ses composants définitivement possédés.

Ce suivi se compose récursivement dans les structures et les tuples imbriqués. Chaque composant conserve ses obligations et sa destination effective, y compris lorsque celle-ci dépend d'un chemin conditionnel. Cette sémantique ne fixe pas l'encodage physique des informations de suivi.

### Itérateur

```corbo
fn iter(self) -> Iterator<T> {
    return Iterator { data: self, cursor: 0 };
}
```

Au site d'appel, `Iterator.data → self → data` se résout en `Iterator.data → data`. La disparition du paramètre intermédiaire ne supprime pas l'obligation envers l'appelant. Le résultat possède définitivement son curseur, mais temporairement la collection.

```corbo
{
    let iter = data.iter();
    while let Some(value) = iter.next() {
        process(value);
    } // restitution de chaque élément avant l'itération suivante
} // restitution de data
```

L'itérateur ne peut pas survivre à sa destination de restitution. La provenance du résultat doit être connue ou transportée par le compilateur ; le site d'appel résout les paramètres vers les emplacements effectifs.

## 3. Sous-valeurs et collections (CORE-01, CORE-03, CORE-05)

`s.field`, `tab[i]`, `s.vector[i].field` ont la même nature : des sous-valeurs. L'intégrité se résout de proche en proche dans la hiérarchie. Une destination de restitution ne peut être détruite ni invalidée pendant l'acquisition. La restitution porte sur une valeur valide, pas nécessairement le contenu initial. Un contrat retain sur une acquisition partielle encore attachée est incompatible avec sa restitution obligatoire.

Les champs statiquement disjoints peuvent rester disponibles. Pour un accès dynamique, la collection entière est indisponible jusqu'à restitution. Cette décision remplace l'ancienne interdiction générale des transferts par indice dynamique.

### HashMap.get

```corbo
fn get(self, key: read K) -> Option<V> {
    let index = self.find_index(key)?;
    return Some(self.entries[index].value);
}
```

```corbo
{
    let value = map.get(key)?;
    value.update();
} // restitution, pour une valeur V composite acquise temporairement
```

Lorsque le résultat emporte une acquisition partielle, il conserve l'obligation attachée à la sous-valeur. La chaîne est résolue via l'entrée, le vecteur, self puis map. L'emplacement sélectionné dynamiquement est conservé ; il ne doit pas être recalculé à la restitution. Si None est retourné sans acquisition partielle, map est restituée immédiatement. Si V est un primitif scalaire, l'affectation à value copie son contenu : l'acquisition temporaire est restituée après la copie, sans transmettre son attache à value. La gestion de l'attache à travers Option et son déballage relève de l'implémentation.

### Callbacks

```corbo
map.with(key, |value| { process(value); });
map.iterate(|key, value| { process(key); value.update(); });
```

Les valeurs sont restituées au retour du callback. La clé doit être read pour préserver le hachage : c'est un contrat de HashMap, non une règle du langage. Le callback et get ne diffèrent que par la délimitation de l'acquisition.

### Slices

```corbo
{
    let left := data[0..3];
    let right := data[3..6];
    process(left, right);
}
```

Les portions sont des acquisitions partielles ; leur disjonction doit être garantie. Les boucles, break, continue et return doivent respecter les restitutions lors des sorties de scope.

## 4. Duplication et échange (CORE-01)

```corbo
let b = a;             // copie automatique si a est un primitif scalaire
let d = value.clone(); // duplication indépendante définie par le type utilisateur
```

La copie automatique est réservée aux primitifs scalaires : variantes entières, variantes flottantes, bool et char. Elle s'applique aux initialisations et aux affectations scalaires avec `=`, et produit une valeur indépendante sans masquer la source. Il n'y a pas d'opération `dup` ni d'opérateur d'affectation supplémentaire.

Il n'existe pas de trait, d'annotation ni d'implémentation utilisateur de Copy. Les structs, enums, tuples, collections et autres types ne bénéficient pas de la duplication builtin, même lorsque tous leurs champs sont des primitifs scalaires.

La duplication d'un type utilisateur passe par `clone()`, implémenté par son auteur ; aucun clone n'est généré automatiquement. Cette méthode produit une valeur indépendante et reste soumise aux règles ordinaires de propriété et de restitution. Elle ne duplique pas un handle partagé dans le code ordinaire.

Une acquisition temporaire d'un primitif peut servir de source à une affectation scalaire. La nouvelle valeur est possédée indépendamment ; ni le label ni les obligations de la source ne sont dupliqués. La source reste soumise à ses propres obligations, et sa copie ne réactive pas un propriétaire masqué. La source doit être active, complète et valide.

Pour un label scalaire a déjà actif, `a = b` copie le contenu de b sous le contrat courant de a, comme `a = 42` ; les obligations de restitution de a sont conservées. b reste actif et inchangé. Les passages d'arguments et les retours ne réalisent pas cette copie automatique.

`*` est réservé au déréférencement des smart pointers, notamment `A<T>` et `Mow<T>`. Il permet l'accès à leur valeur sous les règles d'acquisition et de restitution ; il ne réalise pas de duplication. Pour un primitif scalaire, `let a = *p` copie le contenu, puis restitue l’acquisition de lecture. Pour une valeur composite, `let a := *p` exprime l’acquisition temporaire, sous réserve d’une origine de restitution valide ; `=` ne doit pas effectuer implicitement une acquisition partielle temporaire.

```corbo
fn swap(a: u32, b: u32) {
    let tmp = a;
    a = b;
    b = tmp;
}
```

Pour les types complexes, `a.swap(b)` est une opération propre au type, qui acquiert les deux valeurs et les restitue. Aucun swap générique n'est exigé. Son implémentation concrète doit respecter les règles ; elle n'est pas démontrée par la seule signature.

### 4.1 Constantes : lecture et matérialisation

**Politique implémentée, provisoire — à challenger.** Les décisions de cette
section restent ouvertes à révision, y compris la matérialisation des scalaires
par `=` et l’interdiction d’affectation directe des constantes `str`.

Une constante est une valeur immuable, toujours `read`, et non une variable
ni une adresse de propriété. Son symbole identifie sa définition ; sa lecture
ne crée aucun propriétaire, ne masque aucun label et n'impose aucune restitution.
Plusieurs lectures peuvent coexister. Les acquisitions `read` ordinaires gardent
leurs règles de propriété exclusive et de restitution.

Une constante `str` peut servir d'entrée en lecture, par exemple pour une
recherche dans une chaîne. Son affectation ou initialisation directe dans une
variable est interdite. Une construction explicite de chaîne peut matérialiser
une valeur indépendante à partir de cette constante ; seul le résultat reçoit
une identité de propriété. L'origine constante reste connue lors des passages
d'arguments et des retours : retourner la même constante via une fonction ne
permet pas de contourner cette restriction.

Cette décision ne rend pas les variables `str` copiables et ne génère pas de
clone implicite pour les types utilisateur. Le placement physique des données
constantes et leur évaluation relèvent d'étapes distinctes. Les primitives
envisagées sont décrites dans `OWNERSHIP_VALIDATION_PROCESS.md`, section 6.6 ;
leur intégration est implémentée et documentée dans
`docs/stages/37-constants-recursive-contracts.md`.

## 5. Nettoyage et fin de vie (CORE-03, CORE-06)

Les valeurs définitivement possédées sont nettoyées et détruites automatiquement en fin de portée, dans l'ordre inverse des déclarations sous réserve des dépendances de restitution. `clean()` est vide par défaut et redéfinissable ; il restitue toujours self avant la destruction effective des champs et la libération mémoire. Une restitution ordinaire n'appelle pas clean sur la valeur restituée.

`#(drop: variable)` est une instruction facultative de fin de vie anticipée. Elle désactive le label ; pour une valeur temporaire, la restitution reste obligatoire. La destruction anticipée ne doit pas invalider une destination de restitution encore active.

## 6. Partage et concurrence

`A<T>` représente une allocation dans un pool à propriétaire unique. `Mow<T>` est monothread, not Send, avec descriptor stable, compteur de handles et état d'acquisition. `Mow::new` est retain. Le partage de handles est contrôlé en interne ; with acquiert exclusivement et restitue via callback, of récupère une copie indépendante par clonage. Le dernier handle détruit la ressource. Une double acquisition dynamique déclenche failure. Une allocation sur stack exige que les handles ne survivent pas au descriptor ; la vérification dynamique du compteur avant libération peut compléter l'analyse statique. Voir `MOW.md` pour les détails et les cycles non résolus.

Le déréférencement de `Mow` est soumis au même contrôle d'acquisition exclusive. Cette acquisition reste active jusqu'à la restitution de la valeur ; le déréférencement ne contourne ni ce contrôle ni les obligations de durée de vie.

La création de threads appartient à la std. Le contrat exige des captures
`send`, initialisées avec `retain` : elles ne sont pas restituées à
leur source. Cette initialisation établit leur possession définitive. L'entrée
de thread reçoit le descripteur de closure avec `retain`. Ces opérations restent
soumises aux vérifications ordinaires de propriété ; le compilateur n'ajoute pas
de modèle distinct de concurrence dans la validation de propriété. Les closures
ordinaires conservent leurs règles de capture par défaut.

Les annotations `branch` et `join` sont supprimées de la grammaire et de l'AST,
y compris les formes avec appel de join et `result.await`. La stratégie mémoire
s'appuie sur les effets de propriété validés et les contrats ordinaires de la std,
sans métadonnée de branche ou de synchronisation.

Le mutex applique l'exclusivité en contexte multithread. La restitution précède
la libération du verrou ; ses effets de synchronisation nécessitent un contrat
runtime explicite. L'API runtime de création de threads reste à fournir dans la
std. Le compilateur vérifie déjà le marqueur `send`, exprimé dans les contrats
par `value: retain send T`. Les types sont send par défaut ; la déclaration
`struct Local: !send {}` ou `enum Local: !send { Value }` retire cette propriété
au type déclaré. Cette syntaxe remplace `#(thread:transfer=false)`, désormais
rejetée par le compilateur. Les champs stockés, payloads et captures propagent
cette restriction automatiquement et transitivement, même si les déclarations
englobantes ne portent aucun qualificateur explicite.

## 7. Périmètre et points ouverts

`?`, `#(?)`, Error et ses API sont des features décrites dans `ERROR_HANDLING.md`, non des règles core ni des implications propres au modèle Zero Ref. `Mow`, `clean`, `read`, `clone`, la copie automatique des primitifs dans les affectations et drop sont également des mécanismes soumis aux invariants.

Les exemples précédents constituent des cas de conception validés, non des tests exécutés ni une preuve de sûreté. Les choix de conception et de syntaxe restent révisables. La conservation de la destination effective d'un retour conditionnel et le suivi des obligations par composant sont définis ci-dessus ; leur encodage et leur transport concrets restent à concevoir. Les contrats de paramètres utilisent désormais `nom: retain read send Type`, avec des qualificateurs optionnels dans cet ordre. Les récepteurs utilisent `self: read send`, et les paramètres de closure inférés `|value: read send|`. Le marqueur `send` est vérifié lors de la résolution des types ; il ne constitue pas un trait et ne modifie pas les effets de retain/read. Les annotations `branch` et `join` sont supprimées du langage et de l’AST. Les anciens documents de propriété doivent être alignés sur cette révision avant de servir de référence d'implémentation.
